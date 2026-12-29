/* Asks which files the task or phase whose sheet is open has changed. Each ask has the server read
   the repository, so nothing is asked before the user wants it, and nothing by itself again. */

import type {
  ChangedFileAnswer,
  PhaseChanges,
  TaskChanges,
} from "./payloads.ts";
import {
  fileKey,
  isChangedFileAnswer,
  isOnRequest,
  isPassing,
  isPhaseChangesAnswer,
  isTaskChangesAnswer,
  listedFiles,
  whyNoDiff,
} from "./rules/task-changes.ts";
import { getForReply } from "./server.ts";
import type { Reply } from "./server.ts";
import * as StepWorkStore from "./stores/step-work.ts";
import type { StepChanges, Told } from "./stores/step-work.ts";

type Opened = {
  path: string;
  /** Whether the step is in progress now. */
  inProgress: boolean;
  /** Whether a reply is one that this step's changes can be read from. */
  isAnswer: typeof isTaskChangesAnswer | typeof isPhaseChangesAnswer;
  /** What is on its way, by address. */
  requests: Map<string, AbortController>;
};

let opened: Opened | null = null;

/* To be called with the step's address when its sheet opens, before anything else here. */
export function openChanges(
  path: string,
  step: "task" | "phase",
  inProgress: boolean,
): void {
  closeChanges();
  const isAnswer = step === "task" ? isTaskChangesAnswer : isPhaseChangesAnswer;
  opened = { path, inProgress, isAnswer, requests: new Map() };
}

/* To be called when the step goes into or out of progress. */
export function followProgress(inProgress: boolean): void {
  if (opened) opened.inProgress = inProgress;
}

export function closeChanges(): void {
  if (opened) dropRequests(opened);
  opened = null;
}

/* To be called whenever there is another timeline: it says whether changes may be asked for at
   all, and what the agents have done since. */
export function followTimeline(): void {
  const changes = held();
  if (changes && showsAnswer(changes) && !changes.knownLines)
    change({ knownLines: linesNow() });
  askIfWanted();
}

/* Whether a list is shown, or a reason for none that another reading is not expected to change. */
function showsAnswer({ list, unavailable }: StepChanges): boolean {
  return !!list || (!!unavailable && !isPassing(unavailable));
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
  const { isAnswer, inProgress } = opened;
  const atAsking = { knownLines: linesNow(), wasInProgress: inProgress };
  change({ request: "asked", isFirst: changes.request === "notAsked" });
  void ask(opened, opened.path + "/changes", (reply) => {
    if (reply?.status === 404) {
      change({ request: "none" });
    } else if (!reply?.ok || !isAnswer(reply.body)) {
      change({ request: "failed" });
    } else if ("changes" in reply.body) {
      takeList(reply.body.changes, atAsking);
    } else {
      const { unavailable } = reply.body;
      const isLasting = !isPassing(unavailable);
      /* What is still on its way is for a file of the list that goes. */
      if (isLasting && opened) dropRequests(opened);
      change({
        ...(isLasting && {
          ...StepWorkStore.NO_CHANGES,
          ...atAsking,
        }),
        isUnfolded: held()?.isUnfolded ?? false,
        isByTask: held()?.isByTask ?? false,
        request: "answered",
        unavailable,
      });
    }
  });
}

/* The unfolded files stay so. Those whose diffs came by themselves show what they had until the
   answers to the same questions are there. */
function takeList(
  list: TaskChanges | PhaseChanges,
  atAsking: Pick<StepChanges, "knownLines" | "wasInProgress">,
): void {
  const changes = held();
  if (!opened || !changes) return;
  dropRequests(opened);
  /* By key, since two commits of one task may list the same file. */
  const unfolded = new Map(
    listedFiles(list)
      .filter(
        ({ key, file }) =>
          changes.unfoldedFiles.has(key) && whyNoDiff(file) === null,
      )
      .map((listed) => [listed.key, listed]),
  );
  const asked = [...unfolded.values()].filter(({ file }) => isOnRequest(file));
  change({
    request: "answered",
    list,
    unavailable: null,
    ...atAsking,
    unfoldedFiles: new Set(unfolded.keys()),
    files: new Map(
      [...changes.files].filter(
        ([key, file]) =>
          file.state === "told" && asked.some((listed) => listed.key === key),
      ),
    ),
  });
  asked.forEach(({ file, task }) => readFile(file.path, task));
}

export function showByTask(isByTask: boolean): void {
  change({ isByTask });
}

/* Folds the diff of a file, or unfolds it. */
export function pressFile(path: string, task: string | null = null): void {
  const changes = held();
  const key = fileKey(task, path);
  const file =
    changes?.list &&
    listedFiles(changes.list).find((listed) => listed.key === key)?.file;
  if (!changes || !file || whyNoDiff(file) !== null) return;
  const unfoldedFiles = new Set(changes.unfoldedFiles);
  const isUnfolded = !unfoldedFiles.delete(key);
  if (isUnfolded) unfoldedFiles.add(key);
  change({ unfoldedFiles });
  const answer = changes.files.get(key);
  const isMissing = !answer || answer.state === "failed";
  if (isUnfolded && isOnRequest(file) && isMissing) readFile(path, task);
}

export function readFile(path: string, task: string | null = null): void {
  if (!opened || !mayAsk()) return;
  const key = fileKey(task, path);
  if (held()?.files.get(key)?.state !== "told")
    takeFile(key, { state: "awaited" });
  const ofTask = task === null ? "" : "&task=" + encodeURIComponent(task);
  const url =
    opened.path + "/changes/file?path=" + encodeURIComponent(path) + ofTask;
  void ask(opened, url, (reply) => {
    takeFile(
      key,
      reply?.ok && isChangedFileAnswer(reply.body)
        ? { state: "told", answer: reply.body }
        : { state: "failed" },
    );
  });
}

function takeFile(key: string, answer: Told<ChangedFileAnswer>): void {
  const changes = held();
  if (changes) change({ files: new Map(changes.files).set(key, answer) });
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
