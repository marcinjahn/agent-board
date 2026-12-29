/* Asks which files the task whose sheet is open has changed. Each ask has the server read the
   repository, so nothing is asked before the user wants it, and nothing by itself again. */

import type { ChangedFileAnswer, TaskChanges } from "./payloads.ts";
import {
  isChangedFileAnswer,
  isOnRequest,
  isPassing,
  isTaskChangesAnswer,
  whyNoDiff,
} from "./rules/task-changes.ts";
import { getForReply } from "./server.ts";
import type { Reply } from "./server.ts";
import * as StepWorkStore from "./stores/step-work.ts";
import type { StepChanges, Told } from "./stores/step-work.ts";

type Opened = {
  path: string;
  /** What is on its way, by address. */
  requests: Map<string, AbortController>;
};

let opened: Opened | null = null;

/* To be called with the task's address when its sheet opens, before anything else here. */
export function openChanges(path: string): void {
  closeChanges();
  opened = { path, requests: new Map() };
}

export function closeChanges(): void {
  if (opened) dropRequests(opened);
  opened = null;
}

/* To be called whenever there is another timeline: it says whether changes may be asked for at
   all, and what the agents have done since. */
export function followTimeline(): void {
  const changes = held();
  if (changes?.list && !changes.knownLines) change({ knownLines: linesNow() });
  askIfWanted();
}

export function foldChanges(): void {
  const changes = held();
  if (!changes) return;
  change({ isUnfolded: !changes.isUnfolded });
  askIfWanted();
}

function askIfWanted(): void {
  const changes = held();
  if (changes?.isUnfolded && changes.request === "notAsked") readChanges();
}

export function readChanges(): void {
  const changes = held();
  if (!opened || !changes || changes.request === "asked" || !mayAsk()) return;
  const knownLines = linesNow();
  change({ request: "asked" });
  void ask(opened, opened.path + "/changes", (reply) => {
    if (reply?.status === 404) {
      change({ request: "none" });
    } else if (!reply?.ok || !isTaskChangesAnswer(reply.body)) {
      change({ request: "failed" });
    } else if ("changes" in reply.body) {
      takeList(reply.body.changes, knownLines);
    } else {
      const { unavailable } = reply.body;
      change({
        ...(!isPassing(unavailable) && StepWorkStore.NO_CHANGES),
        isUnfolded: held()?.isUnfolded ?? false,
        request: "answered",
        unavailable,
      });
    }
  });
}

/* The unfolded files stay so. Those whose diffs came by themselves show what they had until the
   answers to the same questions are there. */
function takeList(
  list: TaskChanges,
  knownLines: StepChanges["knownLines"],
): void {
  const changes = held();
  if (!opened || !changes) return;
  dropRequests(opened);
  const unfolded = list.files.filter(
    (file) => changes.unfoldedFiles.has(file.path) && whyNoDiff(file) === null,
  );
  const asked = unfolded.filter(isOnRequest).map(({ path }) => path);
  change({
    request: "answered",
    list,
    unavailable: null,
    knownLines,
    unfoldedFiles: new Set(unfolded.map(({ path }) => path)),
    files: new Map(
      [...changes.files].filter(
        ([path, file]) => file.state === "told" && asked.includes(path),
      ),
    ),
  });
  asked.forEach(readFile);
}

/* Folds the diff of a file, or unfolds it. */
export function pressFile(path: string): void {
  const changes = held();
  const file = changes?.list?.files.find((listed) => listed.path === path);
  if (!changes || !file || whyNoDiff(file) !== null) return;
  const unfoldedFiles = new Set(changes.unfoldedFiles);
  const isUnfolded = !unfoldedFiles.delete(path);
  if (isUnfolded) unfoldedFiles.add(path);
  change({ unfoldedFiles });
  const answer = changes.files.get(path);
  const isMissing = !answer || answer.state === "failed";
  if (isUnfolded && isOnRequest(file) && isMissing) readFile(path);
}

export function readFile(path: string): void {
  if (!opened || !mayAsk()) return;
  if (held()?.files.get(path)?.state !== "told")
    takeFile(path, { state: "awaited" });
  const url = opened.path + "/changes/file?path=" + encodeURIComponent(path);
  void ask(opened, url, (reply) => {
    takeFile(
      path,
      reply?.ok && isChangedFileAnswer(reply.body)
        ? { state: "told", answer: reply.body }
        : { state: "failed" },
    );
  });
}

function takeFile(path: string, answer: Told<ChangedFileAnswer>): void {
  const changes = held();
  if (changes) change({ files: new Map(changes.files).set(path, answer) });
}

/* Hands over the reply, or null if none came; nothing once the request is dropped. The same is
   never on its way twice. */
async function ask(
  { requests }: Opened,
  url: string,
  take: (reply: Reply | null) => void,
): Promise<void> {
  requests.get(url)?.abort();
  const request = new AbortController();
  requests.set(url, request);
  const reply = await getForReply(url, request.signal).catch(() => null);
  if (request.signal.aborted) return;
  requests.delete(url);
  take(reply);
}

function dropRequests({ requests }: Opened): void {
  for (const request of requests.values()) request.abort();
  requests.clear();
}

/* Not before the timeline has come or failed, since it says whether the user has switched this
   off. */
function mayAsk(): boolean {
  const timeline = StepWorkStore.work.value?.timeline;
  if (!timeline || timeline.state === "awaited") return false;
  return timeline.state !== "told" || timeline.answer.setting !== "off";
}

function linesNow(): StepChanges["knownLines"] {
  const timeline = StepWorkStore.work.value?.timeline;
  return timeline?.state === "told" ? timeline.answer.lines : null;
}

function held(): StepChanges | null {
  return StepWorkStore.work.value?.changes ?? null;
}

function change(part: Partial<StepChanges>): void {
  const work = StepWorkStore.work.value;
  if (work)
    StepWorkStore.work.value = {
      ...work,
      changes: { ...work.changes, ...part },
    };
}
