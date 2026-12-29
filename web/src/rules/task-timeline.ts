/* The rows and the head of the block that says line by line what the agents of a task did. */

import type { TaskTimeline, TimelineLine } from "../payloads.ts";
import type { RowMark } from "./row-marks.ts";
import { duration, instant, tookFor } from "./time-ago.ts";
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
  /** What unfolds under the text. */
  command: string;
  isCut: boolean;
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
    "unknown",
    { mark: { drawing: "question", tone: "idle" }, word: "outcome not known" },
  ],
  [
    "outsideWorkspace",
    {
      mark: { drawing: "folder", tone: "idle" },
      word: "outside its workspace",
    },
  ],
]);

const CLOCK = new Intl.DateTimeFormat("en-GB", {
  hour: "2-digit",
  minute: "2-digit",
});
const DAY = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "short",
});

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

function spanText({ lines, earlier }: TaskTimeline, now: number): string {
  const first = lines[0];
  if (!first) return "";
  if (earlier === null) return duration(first.at, lines.at(-1)?.at) ?? "";
  const clock = clockText(first.at, now);
  return clock && "since " + clock;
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
  const helpers = helperNames(lines);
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
    const isHelpers = kind !== "helper" && line.agent !== undefined;
    return {
      ...row,
      marks: line.marks.flatMap((mark) => markOf(mark, line, now) ?? []),
      took: tookFor(line.durationMs ?? 0),
      count: countText(line),
      agent: (isHelpers && helpers.get(line.agent ?? "")) || "",
      command: (setting === "full" && line.command?.text) || "",
      isCut: line.command?.cut === true,
    };
  });
}

const NOTHING_MORE = {
  marks: [],
  took: "",
  count: "",
  agent: "",
  command: "",
  isCut: false,
};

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

/* By the id of the agent. A helper is called by what it was begun for. */
function helperNames(lines: TimelineLine[]): Map<string, string> {
  return new Map(
    lines.flatMap(({ kind, agent, text }): [string, string][] =>
      kind === "helper" && agent !== undefined
        ? [[agent, text && text !== HELPER_BEGAN ? text : "a helper"]]
        : [],
    ),
  );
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

/* The time of day in the user's zone, after the day where that is not the day of `beside`. */
function clockText(at: string, beside: number): string {
  const time = instant(at);
  if (time === null) return "";
  const clock = CLOCK.format(time);
  const isSameDay =
    new Date(time).toDateString() === new Date(beside).toDateString();
  return isSameDay ? clock : DAY.format(time) + " " + clock;
}
