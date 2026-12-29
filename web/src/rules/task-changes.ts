/* The words for the files that a task has changed. They come from the server's reading of the
   repository, whose texts are plain text, never markup. */

import type {
  ChangedFile,
  ChangedFileAnswer,
  ChangesSum,
  ChangesUnavailable,
  FileDiff,
  FileList,
  PhaseChanges,
  PhaseChangesAnswer,
  TaskChanges,
  TaskChangesAnswer,
  TaskTimeline,
  TimelineLine,
} from "../payloads.ts";
import { editedFiles, editedNoFileOfTask } from "./edited-files.ts";
import { counted, filesText } from "./task-activity.ts";

export const SWITCHED_OFF = "Switched off in the board's configuration.";
export const NOT_SENT = "The host did not send the changes.";
export const DIFF_NOT_SENT = "The host did not send the diff.";

const NOT_READ = "The host could not read the changes.";
const NOT_SHOWN = "not shown";

/* ---------- what is a reply ---------- */

export function isTaskChangesAnswer(
  reply: unknown,
): reply is TaskChangesAnswer {
  const sent = reply as {
    changes?: Partial<TaskChanges>;
    unavailable?: unknown;
  } | null;
  if (!sent?.changes) return isUnavailable(sent?.unavailable);
  return typeof sent.changes.from === "string" && isFileList(sent.changes);
}

export function isPhaseChangesAnswer(
  reply: unknown,
): reply is PhaseChangesAnswer {
  const sent = reply as {
    changes?: Partial<PhaseChanges>;
    unavailable?: unknown;
  } | null;
  if (!sent?.changes) return isUnavailable(sent?.unavailable);
  const { endsAt, tasks } = sent.changes;
  return (
    typeof endsAt === "string" &&
    isFileList(sent.changes) &&
    Array.isArray(tasks) &&
    tasks.every((one) => typeof one?.subject === "string" && isFileList(one))
  );
}

export function isChangedFileAnswer(
  reply: unknown,
): reply is ChangedFileAnswer {
  const sent = reply as { file?: unknown; unavailable?: unknown } | null;
  return sent?.file
    ? isChangedFile(sent.file)
    : isUnavailable(sent?.unavailable);
}

function isFileList(list: Partial<FileList>): boolean {
  const { files, moreFiles, sum } = list;
  return (
    Array.isArray(files) &&
    files.every(isChangedFile) &&
    typeof moreFiles === "number" &&
    [sum?.files, sum?.added, sum?.removed, sum?.uncounted].every(
      (count) => typeof count === "number",
    )
  );
}

function isChangedFile(file: unknown): boolean {
  const sent = file as Partial<ChangedFile> | null;
  return (
    typeof sent?.path === "string" &&
    typeof sent.change === "string" &&
    typeof sent.diff?.state === "string"
  );
}

function isUnavailable(told: unknown): boolean {
  return (
    typeof (told as Partial<ChangesUnavailable> | null | undefined)?.kind ===
    "string"
  );
}

/* ---------- the head ---------- */

/* What the agents have edited, for as long as git's own count is not known. */
export function editedHead(
  timeline: TaskTimeline,
  inProgress: boolean,
): string {
  return filesText(editedFiles(timeline), inProgress);
}

export type LineCounts = { added: string; removed: string };

/* Git's count, null where no file has changed. */
export function changedHead(sum: ChangesSum): {
  changed: { files: string; counts: LineCounts } | null;
  notCounted: string;
} {
  return {
    changed:
      sum.files > 0
        ? {
            files: sum.files + " changed",
            counts: signed(sum.added, sum.removed),
          }
        : null,
    notCounted: sum.uncounted > 0 ? sum.uncounted + " not counted" : "",
  };
}

export function signed(added: number, removed: number): LineCounts {
  return { added: "+" + added, removed: "−" + removed };
}

/* Whether something that may have changed files has ended since `known` were the newest lines. It
   goes by the lines and not by the clock, which the page and the server do not share. */
export function hasChangedSince(
  known: TimelineLine[],
  lines: TimelineLine[],
): boolean {
  const before = new Set(known.filter(mayHaveChanged).map(lineKey));
  const first = known[0] ? Date.parse(known[0].at) : -Infinity;
  return lines.some(
    (line) =>
      mayHaveChanged(line) &&
      !(Date.parse(line.at) < first) &&
      !before.has(lineKey(line)),
  );
}

/* The marks of a line that stands for several calls are those of the last one. */
function mayHaveChanged(line: TimelineLine): boolean {
  if (line.kind === "edit") return !editedNoFileOfTask(line);
  if (line.kind !== "command") return false;
  return (
    (line.count ?? 1) > 1 ||
    !line.marks.some((mark) => ["running", "denied", "refused"].includes(mark))
  );
}

function lineKey({ at, kind, text, agent, count, marks }: TimelineLine) {
  return JSON.stringify([at, kind, text, agent, count, marks]);
}

/* ---------- a file ---------- */

/* A file of a list: of the whole list without a `task`, else of that task's part of a phase. */
export type ListedFile = {
  key: string;
  task: string | null;
  file: ChangedFile;
};

/* One value for the file at `path` of `task`: no path holds a NUL. */
export function fileKey(task: string | null, path: string): string {
  return task === null ? path : task + "\0" + path;
}

/* The files whose diffs can be asked for. Those of a commit of a phase that belongs to no known
   task cannot, since there is nothing to name it by. */
export function listedFiles(list: TaskChanges | PhaseChanges): ListedFile[] {
  const listed = (task: string | null, files: ChangedFile[]) =>
    files.map((file) => ({ key: fileKey(task, file.path), task, file }));
  const commits = "tasks" in list ? list.tasks : [];
  return [
    ...listed(null, list.files),
    ...commits.flatMap(({ task, files }) =>
      task === undefined ? [] : listed(task, files),
    ),
  ];
}

const KINDS = new Map<string, string>([
  ["added", "added"],
  ["deleted", "deleted"],
  ["renamed", "renamed"],
  ["typeChanged", "type changed"],
]);

/* Empty for a file that is only modified. */
export function kindWord({ change }: ChangedFile): string {
  return KINDS.get(change) ?? "";
}

/* Null where the lines were not counted, and where only the name has changed. */
export function lineCounts({
  change,
  added,
  removed,
}: ChangedFile): LineCounts | null {
  if (added === undefined || removed === undefined) return null;
  const isOnlyRenamed = change === "renamed" && !added && !removed;
  return isOnlyRenamed ? null : signed(added, removed);
}

/* The directory with its last slash, and the name. */
export function pathParts(path: string): { directory: string; name: string } {
  const at = path.lastIndexOf("/") + 1;
  return { directory: path.slice(0, at), name: path.slice(at) };
}

export function moreFilesText(moreFiles: number): string {
  return moreFiles > 0 ? "and " + counted(moreFiles, "more file") : "";
}

/* Whether the diff comes only when it is asked for by itself. */
export function isOnRequest({ diff }: ChangedFile): boolean {
  return diff.state === "folded" || diff.state === "onRequest";
}

/* Null for a file whose diff can be unfolded. */
export function whyNoDiff(file: ChangedFile): string | null {
  if (isOnRequest(file)) return null;
  const shown = shownDiff(file);
  return "why" in shown ? shown.why : null;
}

/* The one place that hands out the text of a diff: with any other state than `shown`, a text that
   came along is content that is not to be seen. */
export function shownDiff({
  diff,
}: ChangedFile): { text: string } | { why: string } {
  switch (diff.state) {
    case "shown":
      return typeof diff.text === "string"
        ? { text: diff.text }
        : { why: NOT_SHOWN };
    case "tooLarge":
      return { why: "too large to show" };
    case "binary":
      return { why: binaryText(diff) };
    case "notShown":
      return { why: WITHHELD.get(diff.reason ?? "") ?? NOT_SHOWN };
    default:
      return { why: NOT_SHOWN };
  }
}

const WITHHELD = new Map<string, string>([
  ["denied", NOT_SHOWN],
  ["filtered", "not shown: a filter transforms this file"],
  ["submodule", "not shown: a submodule"],
  ["conflict", "not shown: it has a conflict"],
  ["directory", "not shown: a directory"],
  ["notRead", "not shown: it was not read"],
]);

function binaryText({ before, after }: FileDiff): string {
  const sizes = [before, after]
    .filter((size) => size !== undefined)
    .map(sizeText);
  return ["binary", sizes.join(" → ")].filter(Boolean).join(", ");
}

function sizeText(bytes: number): string {
  if (bytes < 1000) return bytes === 1 ? "1 byte" : bytes + " bytes";
  const kilobytes = Math.round(bytes / 1000);
  return kilobytes < 1000
    ? kilobytes + " kB"
    : (bytes / 1_000_000).toFixed(1) + " MB";
}

/* ---------- how the reading is doing ---------- */

export type Reading = {
  isUnfolded: boolean;
  request: "notAsked" | "asked" | "answered" | "failed" | "none";
  isFirst: boolean;
  list: TaskChanges | PhaseChanges | null;
  unavailable: ChangesUnavailable | null;
  knownLines: TimelineLine[] | null;
  wasInProgress: boolean;
};

export type StepNow = {
  isPhase: boolean;
  inProgress: boolean;
  lines: TimelineLine[];
};

/* The sentence on the reading of the changes, and whether another reading is offered. */
export function readingStatus(
  {
    isUnfolded,
    request,
    isFirst,
    unavailable,
    knownLines,
    wasInProgress,
  }: Reading,
  { isPhase, inProgress, lines }: StepNow,
): { text: string; canReadAgain: boolean } {
  /* What a running phase has changed cannot be told from here, so it can always be read again. */
  const isMoving = isPhase && inProgress;
  const isAsked = request === "asked";
  const isNewer = !!knownLines && hasChangedSince(knownLines, lines);
  const hasEnded = wasInProgress && !inProgress;
  let text = "";
  let canReadAgain = false;
  if (isAsked || request === "notAsked") {
    if (isUnfolded) text = "Reading the changes…";
    canReadAgain = isAsked && !isFirst;
  } else if (request === "failed") {
    text = NOT_SENT;
    canReadAgain = true;
  } else if (unavailable) {
    text = unavailableText(unavailable);
    canReadAgain =
      isPassing(unavailable) ||
      (unavailable.kind !== "switchedOff" && (isMoving || isNewer || hasEnded));
  } else if (isNewer) {
    text = "Changed since";
    canReadAgain = true;
  } else if (hasEnded) {
    text = "Read while it was in progress";
    canReadAgain = true;
  } else {
    canReadAgain = isMoving;
  }
  return { text, canReadAgain };
}

/* ---------- why there are none ---------- */

const UNAVAILABLE = new Map<string, string>([
  ["notStarted", "Git could not be started on the host."],
  ["timedOut", "Reading the changes took too long."],
  ["failed", NOT_READ],
  ["cannotBeRead", "Its changes cannot be read."],
  ["notRecorded", "Its commit is not recorded."],
  ["hasConflict", "A commit has a conflict; the files are not listed."],
  ["switchedOff", SWITCHED_OFF],
  ["busy", "The host is busy reading this repository."],
]);

const BY_REASON = new Map<string, string>([
  ["cannotBeRead gitTooOld", "The host's git is too old to read the changes."],
  [
    "cannotBeRead privateDirectoryOpen",
    "The board's private directory is open to others, so nothing is read.",
  ],
  ["notRecorded nothingKnown", "Where its changes are is not known."],
  ["notRecorded commitNotFound", "Its commit was not found in its phase."],
  ["notRecorded commitAmbiguous", "Which commit is its own is not certain."],
  ["notRecorded baseNotRecorded", "Its base is not recorded."],
  ["notRecorded baseDoesNotFit", "Its base does not fit its commits."],
]);

const PASSING = ["notStarted", "timedOut", "failed", "busy"];

export function unavailableText({ kind, reason }: ChangesUnavailable): string {
  return (
    BY_REASON.get(kind + " " + reason) ?? UNAVAILABLE.get(kind) ?? NOT_READ
  );
}

/* Whether another reading may well bring what this one did not. */
export function isPassing({ kind }: ChangesUnavailable): boolean {
  return PASSING.includes(kind);
}
