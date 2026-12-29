/* The page's rules for the place of the initiative: what its head says, how the phases of a plan are
   grouped and counted, which mark a phase or a task carries, and the flat list of rows below the
   head. What a phase or a task says when it is opened by itself is in `initiative-step.ts`.

   What a phase or a task is doing is the server's to say, in its `says`: the page draws that
   sentence and derives none of its own.

   A summary is the `initiative` field of a session, a plan the reply of
   `GET /api/sessions/<sid>/initiative`. Their texts come from files, so everything returned here is
   plain text, never markup. */

import type {
  CurrentPhase,
  InitiativeDetail,
  InitiativeSummary,
  LeftOut,
  Phase as SentPhase,
  PhaseTask,
  PlanProblem,
  Says as SentSays,
} from "../payloads.ts";
import type { Folds } from "../views.ts";
import { saysTime } from "./line-parts.ts";
import type { LinePart } from "./line-parts.ts";
import { isUnderWay, waitsForUser } from "./step-sentences.ts";
import { instant } from "./time-ago.ts";

type Fields = Record<string, unknown>;

/* The types of what `isSummary()` and `isPlan()` let through. An earlier server may leave out
   all but the fields named as `Needed`, and a later one may send marks unknown here. */
type Checked<
  Sent,
  Needed extends keyof Sent,
  Rest extends keyof Sent = never,
> = Pick<Sent, Needed> & { [Field in Rest]?: Sent[Field] | null };

/* `short` is said of a phase alone, and not by an earlier server. */
export type Says = { text: string; mark: string; short?: string | null };

type Told = { says?: Says | null };

export type Problem = Checked<PlanProblem, "reason", "since" | "readAt">;

export type Current = Told &
  Checked<CurrentPhase, "id" | "done" | "total" | "split", "title" | "changed">;

export type Summary = Checked<
  InitiativeSummary,
  "slug" | "stamp" | "total" | "counts" | "currentCount"
> & { current?: Current | null; problem?: Problem | null };

export type Task = Told &
  Checked<
    PhaseTask,
    "id",
    | "title"
    | "status"
    | "type"
    | "model"
    | "outcome"
    | "decision"
    | "startedAt"
    | "completedAt"
    | "description"
  > & {
    /** Not checked: a plan whose result is no text is still a plan. */
    result?: unknown;
  };

export type Phase = Told &
  Checked<
    SentPhase,
    "id",
    | "title"
    | "status"
    | "branch"
    | "prUrl"
    | "commitUrl"
    | "problem"
    | "problemSince"
    | "readAt"
    | "changed"
    | "leftOut"
    | "startedAt"
    | "completedAt"
    | "description"
    | "ended"
    | "waitsFor"
    | "splitStartedAt"
  > & { tasks?: Task[] | null };

/* What a phase and a task have alike. */
export type Step = Told &
  Checked<
    PhaseTask,
    "id",
    "title" | "status" | "startedAt" | "completedAt" | "description"
  >;

export type Plan = Checked<InitiativeDetail, "slug" | "stamp", "leftOut"> & {
  problem?: Problem | null;
  phases: Phase[];
};

/* The phase in progress: its `sentence`, the `tone` of one that warns, and when its files last
   `changed`. */
export type CurrentLine = {
  id: string;
  title: string | null;
  tasks: string | null;
  sentence: string | null;
  tone: "warn" | null;
  changed: string | null;
};

export type Progress = { done: number; total: number };

export type Line = {
  slug: string;
  phases: string | null;
  progress: Progress | null;
  current: CurrentLine | null;
  more: string | null;
  problem: {
    reason: string;
    since: string | null;
    readAt: string | null;
  } | null;
};

export type Groups = {
  open: Phase[];
  completed: Phase[];
};

export type MarkKind = SentSays["mark"];

/* `forUser` where the sentence asks something of the user. */
export type Mark = { kind: MarkKind; text: string; forUser: boolean };

export type LoadingRow = { key: string; kind: "loading"; text: string };

/* What the head says of the phases in progress: which one and how far it is, and its sentence. */
export type CurrentRow = {
  key: string;
  kind: "current";
  about: string;
  sentence: string | null;
  tone: "warn" | null;
  changed: string | null;
};

export type GroupKey = "waiting" | "work" | "next" | "completed";

/* A phase or a task. `group` is that of the phase, on its tasks too. `parts` are the line under the
   title. A phase says its time there, so only a task has an `age`. */
export type StepRow = {
  key: string;
  kind: "phase" | "task";
  group: GroupKey;
  foldable: boolean;
  open: boolean;
  defaultOpen: boolean;
  id: string;
  title: string;
  mark: Mark;
  done: boolean;
  parts: LinePart[];
  age: { word: "started" | "finished"; at: string } | null;
};

/* What the completed phases are folded under, `count` of them. */
export type CompletedRow = {
  key: string;
  kind: "completed";
  foldable: true;
  open: boolean;
  defaultOpen: false;
  count: number;
};

export type Row = LoadingRow | CurrentRow | StepRow | CompletedRow;

/* A phase and its tasks under the keys that their rows and their folds have. */
export type KeyedPhase = {
  key: string;
  phase: Phase;
  tasks: { key: string; task: Task }[];
};

var KINDS: MarkKind[] = ["done", "running", "waiting", "open", "warn", "other"];

function isRecord(value: unknown): value is Fields {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

function isText(value: unknown): value is string {
  return typeof value === "string";
}

function isAbsent(value: unknown): value is null | undefined {
  return value === null || value === undefined;
}

function isOptionalText(value: unknown): value is string | null | undefined {
  return isAbsent(value) || isText(value);
}

function isCount(value: unknown): value is number {
  return Number.isInteger(value) && (value as number) >= 0;
}

function isProblem(value: unknown): value is Problem | null | undefined {
  return (
    isAbsent(value) ||
    (isRecord(value) &&
      isText(value.reason) &&
      isOptionalText(value.since) &&
      isOptionalText(value.readAt))
  );
}

function isSays(value: unknown): value is Says | null | undefined {
  return (
    isAbsent(value) ||
    (isRecord(value) &&
      isText(value.text) &&
      isText(value.mark) &&
      isOptionalText(value.short))
  );
}

function isLeftOut(value: unknown): value is LeftOut | null | undefined {
  return (
    isAbsent(value) ||
    (isRecord(value) && isCount(value.entries) && isCount(value.fields))
  );
}

function isCurrent(value: unknown): value is Current | null | undefined {
  return (
    isAbsent(value) ||
    (isRecord(value) &&
      isText(value.id) &&
      isOptionalText(value.title) &&
      isCount(value.done) &&
      isCount(value.total) &&
      typeof value.split === "boolean" &&
      isOptionalText(value.changed) &&
      isSays(value.says))
  );
}

/* Fields unknown here are let through, so that a newer server's summary still draws. */
function isSummary(value: unknown): value is Summary {
  return (
    isRecord(value) &&
    isText(value.slug) &&
    isText(value.stamp) &&
    isCount(value.total) &&
    isRecord(value.counts) &&
    Object.keys(value.counts).every(function (status) {
      return isCount((value.counts as Fields)[status]);
    }) &&
    isCurrent(value.current) &&
    isCount(value.currentCount) &&
    isProblem(value.problem)
  );
}

/* What a phase and a task have alike. */
function isStep(value: unknown): value is Fields & Step {
  return (
    isRecord(value) &&
    isText(value.id) &&
    isOptionalText(value.title) &&
    [value.status, value.startedAt, value.completedAt, value.description].every(
      isOptionalText,
    ) &&
    isSays(value.says)
  );
}

function isTask(value: unknown): value is Task {
  return (
    isStep(value) &&
    [value.type, value.model, value.outcome, value.decision].every(
      isOptionalText,
    )
  );
}

function isPhase(value: unknown): value is Phase {
  return (
    isStep(value) &&
    [
      value.branch,
      value.prUrl,
      value.commitUrl,
      value.problem,
      value.problemSince,
      value.readAt,
      value.changed,
      value.ended,
      value.splitStartedAt,
    ].every(isOptionalText) &&
    (isAbsent(value.waitsFor) ||
      (Array.isArray(value.waitsFor) && value.waitsFor.every(isText))) &&
    isLeftOut(value.leftOut) &&
    (isAbsent(value.tasks) ||
      (Array.isArray(value.tasks) && value.tasks.every(isTask)))
  );
}

function isPlan(value: unknown): value is Plan {
  return (
    isRecord(value) &&
    isText(value.slug) &&
    isText(value.stamp) &&
    isProblem(value.problem) &&
    isLeftOut(value.leftOut) &&
    Array.isArray(value.phases) &&
    value.phases.every(isPhase)
  );
}

/* `detail` where it is the plan of `summary`. One of another slug is that of a directory the
   session named before. */
function planOf(summary: Summary, detail: unknown): Plan | null {
  return isPlan(detail) && detail.slug === summary.slug ? detail : null;
}

function counted(number: number, one: string, many?: string): string {
  return number + " " + (number === 1 ? one : many || one + "s");
}

function progress(done: number, total: number, one: string): string {
  return done + " of " + counted(total, one);
}

/* Null for a phase without tasks: its sentence says why it has none. */
function taskCountText(phase: Phase): string | null {
  if (!phase.tasks || !phase.tasks.length) return null;
  var done = phase.tasks.filter(isCompleted).length;
  return progress(done, phase.tasks.length, "task");
}

/* "2 entries and 1 field could not be read", or null where nothing was left out. */
function leftOutText(leftOut: LeftOut | null | undefined): string | null {
  if (!leftOut) return null;
  var parts = [
    leftOut.entries ? counted(leftOut.entries, "entry", "entries") : null,
    leftOut.fields ? counted(leftOut.fields, "field") : null,
  ].filter(Boolean);
  return parts.length ? parts.join(" and ") + " could not be read" : null;
}

function currentOf(current: Current): CurrentLine {
  var says = current.says || null;
  return {
    id: current.id,
    title: current.title || null,
    tasks:
      current.split && current.total
        ? progress(current.done, current.total, "task")
        : null,
    sentence: (says && says.text) || null,
    tone: says && says.mark === "warn" ? "warn" : null,
    changed: current.changed || null,
  };
}

function lineOf(summary: Summary): Line {
  var problem = summary.problem
    ? {
        reason: summary.problem.reason,
        since: summary.problem.since || null,
        readAt: summary.problem.readAt || null,
      }
    : null;
  var empty =
    summary.total === 0 &&
    Object.keys(summary.counts).every(function (status) {
      return summary.counts[status] === 0;
    });
  var line: Line = {
    slug: summary.slug,
    phases: null,
    progress: null,
    current: null,
    more: null,
    problem: problem,
  };
  if (problem && empty) return line;
  line.progress = {
    done: summary.counts.completed || 0,
    total: summary.total,
  };
  line.phases =
    progress(line.progress.done, line.progress.total, "phase") + " done";
  if (!summary.current) return line;
  line.current = currentOf(summary.current);
  if (summary.currentCount > 1)
    line.more = "and " + (summary.currentCount - 1) + " more in progress";
  return line;
}

function isCompleted(step: Step): boolean {
  return step.status === "completed";
}

function isInProgress(step: Step): boolean {
  return step.status === "in_progress";
}

function hasBegun(step: Step): boolean {
  return isInProgress(step) || isCompleted(step) || step.status === "blocked";
}

/* A completed phase that warns is not put away with the finished ones. */
function isFinished(phase: Phase): boolean {
  return isCompleted(phase) && !(phase.says && phase.says.mark === "warn");
}

/* A sorted copy, the lowest `rank` first. Equal ones stay as they stand. */
function sorted(phases: Phase[], rank: (phase: Phase) => number): Phase[] {
  return phases.slice().sort(function (one, other) {
    var a = rank(one);
    var b = rank(other);
    return a === b ? 0 : a < b ? -1 : 1;
  });
}

/* Those without a known end come last, and of equal ones the later in the file is first. */
function latestFirst(phases: Phase[]): Phase[] {
  return sorted(phases.slice().reverse(), function (phase) {
    var ended = instant(phase.ended);
    return ended === null ? Infinity : -ended;
  });
}

/* Gives the depth of a phase of `phases`: how long the longest chain of phases is that it still
   waits for, or Infinity where a chain is a cycle or names no phase of these. */
function depths(phases: Phase[]): (phase: Phase) => number {
  var named = new Map<string, Phase[]>();
  phases.forEach(function (phase) {
    var sharing = named.get(phase.id);
    if (sharing) sharing.push(phase);
    else named.set(phase.id, [phase]);
  });
  var ofPhases = new Map<Phase, number>();
  var ofIds = new Map<string, number>();

  function once<Key>(
    known: Map<Key, number>,
    key: Key,
    depth: () => number,
  ): number {
    var found = known.get(key);
    if (found !== undefined) return found;
    /* What is reached again while it is worked out is in a cycle. */
    known.set(key, Infinity);
    var value = depth();
    known.set(key, value);
    return value;
  }

  function ofPhase(phase: Phase): number {
    return once(ofPhases, phase, function () {
      if (isCompleted(phase) || isInProgress(phase)) return 0;
      var chains = (phase.waitsFor || []).map(function (id) {
        return 1 + ofId(id);
      });
      return Math.max(0, ...chains);
    });
  }

  function ofId(id: string): number {
    return once(ofIds, id, function () {
      var sharing = named.get(id);
      return sharing ? Math.max(...sharing.map(ofPhase)) : Infinity;
    });
  }

  return ofPhase;
}

/* The `open` phases of `plan` in the order they will be done in. An earlier server does not say
   what they wait for, and then they stay in the file's order. */
function nextFirst(open: Phase[], plan: Plan): Phase[] {
  var told = open.every(function (phase) {
    return isCompleted(phase) || !!phase.waitsFor;
  });
  if (!told) return open;
  var depth = depths(plan.phases);
  return sorted(open, function (phase) {
    if (isCompleted(phase)) return -2;
    return isInProgress(phase) ? -1 : depth(phase);
  });
}

function groups(plan: Plan): Groups {
  var completed = latestFirst(plan.phases.filter(isFinished));
  var open = plan.phases.filter(function (phase) {
    return !isFinished(phase);
  });
  return { open: nextFirst(open, plan), completed: completed };
}

/* The mark of a phase or a task. Without a sentence, as from an earlier server, its status is
   shown as written. */
function stepMark(step: Step): Mark {
  var says = step.says;
  if (!says)
    return {
      kind: "other",
      text: step.status ? step.status.replace(/_/g, " ") : "no status",
      forUser: false,
    };
  return {
    kind: markKind(says),
    text: says.text,
    forUser: waitsForUser(says),
  };
}

function markKind(says: Says): MarkKind {
  return KINDS.find((kind) => kind === says.mark) || "other";
}

function groupOf(phase: Phase): GroupKey {
  if (isFinished(phase)) return "completed";
  var says = phase.says;
  if (says && waitsForUser(says)) return "waiting";
  return isCompleted(phase) || isInProgress(phase) || (says && isUnderWay(says))
    ? "work"
    : "next";
}

/* The phases below each label, a completed one that warns first among those in work. */
function openGroups(open: Phase[]): Phase[] {
  var first = open.filter(isCompleted);
  var others = open.filter(function (phase) {
    return !isCompleted(phase);
  });
  return (["waiting", "work", "next"] as GroupKey[]).flatMap(function (group) {
    return first.concat(others).filter(function (phase) {
      return groupOf(phase) === group;
    });
  });
}

function escaped(id: string): string {
  return id.replace(/%/g, "%25").replace(/\//g, "%2F").replace(/#/g, "%23");
}

/* Gives the key part of each id in turn. A repeated id gets a number behind a `#`, which no
   escaped id holds. */
function keyParts(): (id: string) => string {
  var seen = new Map<string, number>();
  return function (id) {
    var times = (seen.get(id) || 0) + 1;
    seen.set(id, times);
    return escaped(id) + (times > 1 ? "#" + times : "");
  };
}

/* A time that cannot be parsed counts as none. */
function readable(time: string | null | undefined): string | null {
  return time && instant(time) !== null ? time : null;
}

/* The phases in the file's order. */
function keyedPhases(plan: Plan): KeyedPhase[] {
  var phaseKey = keyParts();
  return plan.phases.map(function (phase) {
    var key = "phase/" + phaseKey(phase.id);
    var taskKey = keyParts();
    return {
      key: key,
      phase: phase,
      tasks: (phase.tasks || []).map(function (task) {
        return { key: key + "/task/" + taskKey(task.id), task: task };
      }),
    };
  });
}

function ageOf(task: Task): StepRow["age"] {
  var started = isInProgress(task) ? readable(task.startedAt) : null;
  if (started) return { word: "started", at: started };
  var ended = isCompleted(task) ? readable(task.completedAt) : null;
  return ended ? { word: "finished", at: ended } : null;
}

function sentencePart(mark: Mark): LinePart {
  return mark.kind === "warn"
    ? { text: mark.text, tone: "warn" }
    : { text: mark.text };
}

function said(parts: LinePart[]): LinePart[] {
  return parts.filter(function (part) {
    return part.text !== "";
  });
}

/* Since when the phase is worked on. Where it is being split into tasks, that is what the work is,
   and without a readable start of it none is said: the phase's own is another time. */
function workingPart(phase: Phase): LinePart | null {
  var splitting = !isAbsent(phase.splitStartedAt);
  var since = readable(splitting ? phase.splitStartedAt : phase.startedAt);
  if (since) return { text: "working", since: since };
  return splitting ? null : { text: "working" };
}

/* What the short words of the server leave out, because the page has the times. */
function timePart(phase: Phase, mark: Mark, short: string): LinePart | null {
  if (isInProgress(phase) && mark.kind === "running") return workingPart(phase);
  if (!isCompleted(phase) || short) return null;
  var ended = readable(phase.completedAt);
  return ended ? { text: "finished", at: ended } : { text: "done" };
}

/* An earlier server says no short words, and then the whole sentence stands in their place. */
function phaseSays(phase: Phase): LinePart[] {
  var mark = stepMark(phase);
  var short = phase.says && phase.says.short;
  if (isAbsent(short)) return said([sentencePart(mark)]);
  var time = timePart(phase, mark, short);
  var words = sentencePart({ ...mark, text: short });
  /* What the user is asked is a text of any length, and the only one here. */
  if (isInProgress(phase) && mark.kind === "waiting") words.look = "limited";
  var parts = said(time ? [time, words] : [words]);
  return parts.length ? parts : said([sentencePart(mark)]);
}

function phaseParts(phase: Phase): LinePart[] {
  var count = taskCountText(phase);
  var says = phaseSays(phase);
  return count
    ? [{ text: count, spoken: count + " done", look: "whole" }, ...says]
    : says;
}

function taskParts(task: Task): LinePart[] {
  var type = task.type !== "implementation" ? task.type : null;
  return said([
    sentencePart(stepMark(task)),
    { text: type || "" },
    { text: task.model || "" },
    { text: (task.outcome || "").replace(/_/g, " ") },
  ]);
}

function taskRow(key: string, task: Task, group: GroupKey): StepRow {
  return {
    key: key,
    kind: "task",
    group: group,
    foldable: false,
    open: false,
    defaultOpen: false,
    id: task.id,
    title: task.title || "",
    mark: stepMark(task),
    done: isCompleted(task),
    parts: taskParts(task),
    age: ageOf(task),
  };
}

function currentRow(summary: Summary, planned: boolean): CurrentRow | null {
  var line = lineOf(summary);
  var current = line.current;
  if (!current) return null;
  var name = "Phase " + current.id;
  /* Below the head the phase's own row says its title. */
  if (!planned && current.title) name += ": " + current.title;
  return {
    key: "current",
    kind: "current",
    about: [name, current.tasks, line.more].filter(Boolean).join(", "),
    sentence: current.sentence,
    tone: current.tone,
    changed: current.changed,
  };
}

function completedRow(count: number, folds: Folds): CompletedRow {
  var key = "completed";
  return {
    key: key,
    kind: "completed",
    foldable: true,
    open: folds.open(key, false),
    defaultOpen: false,
    count: count,
  };
}

/* The rows of the place, in order: what the head says of the phases in progress, the open phases,
   and what the completed ones are folded under, with them after it while it is open. `plan` is null
   until it has arrived, and `folds` says what is unfolded, under the row's `key`. */
function rows(summary: Summary, plan: Plan | null, folds: Folds): Row[] {
  var current = currentRow(summary, !!plan);
  var head: Row[] = current ? [current] : [];
  if (!plan)
    return [
      ...head,
      { key: "loading", kind: "loading", text: "Loading the plan" },
    ];

  if (!plan.phases.length) return [];

  var keyed = new Map(
    keyedPhases(plan).map(function (one): [Phase, KeyedPhase] {
      return [one.phase, one];
    }),
  );
  var first = plan.phases.find(isInProgress);

  function phaseRows(phase: Phase): StepRow[] {
    var { key, tasks } = keyed.get(phase) as KeyedPhase;
    var group = groupOf(phase);
    var foldable = tasks.length > 0;
    var defaultOpen = phase === first;
    var row: StepRow = {
      key: key,
      kind: "phase",
      group: group,
      foldable: foldable,
      open: foldable && folds.open(key, defaultOpen),
      defaultOpen: defaultOpen,
      id: phase.id,
      title: phase.title || "",
      mark: stepMark(phase),
      done: isFinished(phase),
      parts: phaseParts(phase),
      age: null,
    };
    if (!row.open) return [row];
    return [
      row,
      ...tasks.map(function (one) {
        return taskRow(one.key, one.task, group);
      }),
    ];
  }

  var grouped = groups(plan);
  var steps = openGroups(grouped.open).flatMap(phaseRows);
  if (!grouped.completed.length) return [...head, ...steps];
  var end = completedRow(grouped.completed.length, folds);
  return [
    ...head,
    ...steps,
    end,
    ...(end.open ? grouped.completed.flatMap(phaseRows) : []),
  ];
}

/* Whether the row is one of a phase or a task, and not one that speaks of the whole plan. */
function isStepRow(row: object): row is StepRow {
  return "group" in row;
}

/* Whether the row says how long ago something was, so that its words change as time goes by. */
function isTimed(row: StepRow): boolean {
  return row.age !== null || saysTime(row.parts);
}

function isCompletedRow<Drawn extends object>(
  row: Drawn,
): row is Drawn & CompletedRow {
  return "kind" in row && row.kind === "completed";
}

export {
  isStepRow,
  isTimed,
  isCompletedRow,
  isSummary,
  isPlan,
  planOf,
  isCompleted,
  isInProgress,
  hasBegun,
  isFinished,
  markKind,
  lineOf,
  groupOf,
  groups,
  taskCountText,
  leftOutText,
  stepMark,
  readable,
  keyedPhases,
  rows,
};
