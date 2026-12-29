/* The rows and the head of the block that says line by line what the agents of a task did. */

import type { TaskTimeline, TimelineLine } from "../payloads.ts";
import type { RowMark } from "./row-marks.ts";
import { pathParts } from "./task-changes.ts";
import { clockText, duration, instant, tookFor } from "./time-ago.ts";
import { sameFields, takeOverList } from "./unchanged.ts";

/* Lines before those of the newest answer. */
export type TimelinePage = Pick<TaskTimeline, "lines" | "earlier">;

export type LineMark = { mark: RowMark; word: string };

/* A text is "" where there is nothing to say. */
export type TimelineRow = {
  key: string;
  at: string;
  /** The time of day, after the day where the line before is of another one. */
  clock: string;
  text: string;
  marks: LineMark[];
  took: string;
  count: string;
  /** The helper that did it. */
  agent: string;
  /** On the line where a helper's own helper began: who launched it. */
  launchedBy: string;
  /** How many steps in the line stands: a helper's one, those of a helper's helpers two. */
  depth: 0 | 1 | 2;
  /** What unfolds under the text, one of the two at most. */
  command: string;
  isCut: boolean;
  /** The whole path of the edited file. */
  file: string;
  /** The text with that whole path, where `text` has only the file's name. */
  spoken: string;
};

const HELPER_BEGAN = "a helper began";

/* The kinds this page knows, with the words for a line that comes without a text. */
const KINDS = new Map<string, string>([
  ["edit", ""],
  ["command", ""],
  ["launch", ""],
  ["call", ""],
  ["reads", ""],
  ["launchedAgain", "launched again"],
  ["helper", HELPER_BEGAN],
  ["resumed", "resumed"],
  ["unreadable", "a batch could not be read"],
]);

/* What is known to be of note. The mark `unknown` has no words: it says only that nobody told how the
   call ended, and most of those went well. */
const MARKS = new Map<string, LineMark>([
  ["running", { mark: { drawing: "disc", tone: "accent" }, word: "running" }],
  [
    "failed",
    { mark: { drawing: "trouble-warn", tone: "warn" }, word: "failed" },
  ],
  [
    "interrupted",
    { mark: { drawing: "minus", tone: "idle" }, word: "interrupted" },
  ],
  ["denied", { mark: { drawing: "cross", tone: "idle" }, word: "not allowed" }],
  ["refused", { mark: { drawing: "cross", tone: "idle" }, word: "refused" }],
  [
    "outsideWorkspace",
    {
      mark: { drawing: "folder", tone: "idle" },
      word: "outside its workspace",
    },
  ],
]);

/* The newest answer with the lines of the pages before it, the nearest page first. */
export function withEarlier(
  newest: TaskTimeline,
  pages: TimelinePage[],
): TaskTimeline {
  const oldest = pages.at(-1);
  if (!oldest) return newest;
  return {
    ...newest,
    lines: [...pages.toReversed(), newest].flatMap(({ lines }) => lines),
    earlier: oldest.earlier,
  };
}

/* How many calls there were, and in what time. */
export function timelineHead(timeline: TaskTimeline, now: number): string {
  const { edits, commands, readsAndSearches, others } = timeline.calls;
  const calls = edits + commands + readsAndSearches + others;
  return [
    calls ? calls + (calls === 1 ? " call" : " calls") : "",
    spanText(timeline, now),
  ]
    .filter(Boolean)
    .join(" · ");
}

function spanText(timeline: TaskTimeline, now: number): string {
  const { lines, earlier } = timeline;
  const first = lines[0];
  if (!first) return "";
  const isKeptInPart = lacksEarlier(timeline);
  if (earlier === null && !isKeptInPart)
    return duration(first.at, lines.at(-1)?.at) ?? "";
  const clock = clockText(first.at, now);
  return clock && (isKeptInPart ? "kept since " : "since ") + clock;
}

/* Whether lines are missing before the first one that no question brings back. */
export function lacksEarlier(timeline: TaskTimeline): boolean {
  return timeline.callsNotKept > 0 && timeline.earlier === null;
}

export function timelineRows(
  timeline: TaskTimeline,
  now: number,
): TimelineRow[] {
  const { lines, setting } = timeline;
  const helpers = helpersOf(lines);
  const timesSeen = new Map<string, number>();
  return lines.map((line, index) => {
    const { at, kind, text } = line;
    const name = [at, kind, text].join("|");
    const number = (timesSeen.get(name) ?? 0) + 1;
    timesSeen.set(name, number);
    const row = {
      key: name + "|" + number,
      at,
      clock: clockText(at, instant(lines[index - 1]?.at) ?? now),
      text: text || KINDS.get(kind) || "",
    };
    if (!KINDS.has(kind)) return { ...row, ...NOTHING_MORE };
    const helper = helpers.get(line.agent ?? "");
    const began = kind === "helper";
    return {
      ...row,
      ...NOTHING_MORE,
      marks: line.marks.flatMap((mark) => markOf(mark, line, now) ?? []),
      took: tookFor(line.durationMs ?? 0),
      count: countText(line),
      agent: (!began && helper?.name) || "",
      launchedBy: began ? launchedByText(line, helpers) : "",
      depth: helper?.depth ?? 0,
      command: (setting === "full" && line.command?.text) || "",
      isCut: line.command?.cut === true,
      ...(kind === "edit" && setting === "full" && line.file
        ? editedFile(line.file)
        : {}),
    };
  });
}

const NOTHING_MORE: Omit<TimelineRow, "key" | "at" | "clock" | "text"> = {
  marks: [],
  took: "",
  count: "",
  agent: "",
  launchedBy: "",
  depth: 0,
  command: "",
  isCut: false,
  file: "",
  spoken: "",
};

function editedFile(
  file: string,
): Pick<TimelineRow, "text" | "file" | "spoken"> {
  return {
    text: "edited " + pathParts(file).name,
    file,
    spoken: "edited " + file,
  };
}

/* `next` with each row of `before` that says the same. */
export function takeOverRows(
  before: TimelineRow[],
  next: TimelineRow[],
): TimelineRow[] {
  return takeOverList(before, next, sameRow);
}

function sameRow(before: TimelineRow, next: TimelineRow): boolean {
  return (
    sameFields({ ...before, marks: null }, { ...next, marks: null }) &&
    before.marks.length === next.marks.length &&
    before.marks.every((mark, index) => sameFields(mark, next.marks[index]!))
  );
}

type Helper = { name: string; depth: 1 | 2 };

const NAMELESS_HELPER = "a helper";

/* By the id of the agent. A helper is called by what it was begun for. */
function helpersOf(lines: TimelineLine[]): Map<string, Helper> {
  return new Map(
    lines.flatMap(({ kind, agent, text, launchedBy }): [string, Helper][] => {
      if (kind !== "helper" || agent === undefined) return [];
      const name = text && text !== HELPER_BEGAN ? text : NAMELESS_HELPER;
      return [[agent, { name, depth: launchedBy === undefined ? 1 : 2 }]];
    }),
  );
}

/* The line of the helper that launched it can be on a page that was not asked for. */
function launchedByText(
  { launchedBy }: TimelineLine,
  helpers: Map<string, Helper>,
): string {
  if (launchedBy === undefined) return "";
  return "launched by " + (helpers.get(launchedBy)?.name ?? NAMELESS_HELPER);
}

/* Null for a mark this page does not know. The time of a line that stands for several calls is that
   of the first, and only the last one can be running. */
function markOf(
  name: string,
  line: TimelineLine,
  now: number,
): LineMark | null {
  const known = MARKS.get(name);
  if (!known) return null;
  if (name !== "running" || (line.count ?? 1) > 1) return known;
  const began = instant(line.at);
  if (began === null || now - began < 60000) return known;
  const minutes = duration(line.at, new Date(now).toISOString());
  return { ...known, word: known.word + " " + minutes };
}

/* The text of the reads has their number in it. */
function countText({ kind, count = 1 }: TimelineLine): string {
  return count > 1 && kind !== "reads" ? "×" + count : "";
}
