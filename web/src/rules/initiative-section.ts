/* The page's rules for the initiative section: what its one line says, how the phases of a plan are
   grouped and counted, which sign a phase or a task carries, which pull request item belongs to a
   phase, and the flat list of rows below the line.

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
import * as ItemRules from "./item-rules.ts";
import type { StoredItem } from "./item-rules.ts";
import { duration, instant } from "./time-ago.ts";

type Fields = Record<string, unknown>;

/* The types of what `isSummary()` and `isPlan()` let through. An earlier server may leave out
   all but the fields named as `Needed`, and a later one may send marks unknown here. */
type Checked<Sent, Needed extends keyof Sent, Rest extends keyof Sent = never> =
  Pick<Sent, Needed> & { [Field in Rest]?: Sent[Field] | null };

export type Says = { text: string; mark: string };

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
  >;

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

type Step = Told &
  Checked<
    PhaseTask,
    "id",
    "title" | "status" | "startedAt" | "completedAt" | "description"
  >;

export type Plan = Checked<InitiativeDetail, "slug" | "stamp", "leftOut"> & {
  problem?: Problem | null;
  phases: Phase[];
};

export type CurrentLine = {
  text: string;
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
  completedLabel: string;
};

export type MarkKind = SentSays["mark"];

export type Mark = { kind: MarkKind; sign: string; text: string };

export type PullRequest = {
  label: string;
  href: string | null;
  prState: string | null;
  checks: string | null;
  finished: boolean;
};

export type CommitLink = { label: string; href: string };

/* When a step in progress started, or when a finished one finished and how long it `ran`. */
export type Times = {
  started: string | null;
  finished: string | null;
  ran: string | null;
};

export type LoadingRow = { key: string; kind: "loading"; text: string };

export type CompletedRow = {
  key: string;
  kind: "completed";
  foldable: boolean;
  open: boolean;
  defaultOpen: boolean;
  label: string;
};

export type PhaseRow = Times & {
  key: string;
  kind: "phase";
  foldable: boolean;
  open: boolean;
  defaultOpen: boolean;
  mark: Mark;
  id: string;
  title: string;
  tasks: string | null;
  pr: PullRequest | null;
  branch: string | null;
  commit: CommitLink | null;
  leftOut: string | null;
  problem: string | null;
  problemSince: string | null;
  readAt: string | null;
  splitStarted: string | null;
  changed: string | null;
  description: string | null;
};

export type TaskRow = Times & {
  key: string;
  kind: "task";
  foldable: boolean;
  open: boolean;
  defaultOpen: boolean;
  mark: Mark;
  id: string;
  title: string;
  type: string | null;
  model: string | null;
  outcome: string | null;
  decision: string | null;
  description: string | null;
};

export type Row = LoadingRow | CompletedRow | PhaseRow | TaskRow;

var COMPLETED = "completed";

var SIGNS: Record<MarkKind, string> = {
  done: "✓",
  running: "◐",
  waiting: "‖",
  open: "○",
  warn: "!",
  other: "•",
};
var PULL_URL =
  /^https?:\/\/github\.com\/([^\/?#]+\/[^\/?#]+)\/pull\/(\d+)\/?$/;
var COMMIT_URL =
  /^https:\/\/github\.com\/([^\/?#]+\/[^\/?#]+)\/commit\/([0-9a-f]{40})$/;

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
    (isRecord(value) && isText(value.text) && isText(value.mark))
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
    [
      value.status,
      value.startedAt,
      value.completedAt,
      value.description,
    ].every(isOptionalText) &&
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

/* The phase in progress as the line names it: `text`, the `tone` of a sentence that warns, and
   when its files last `changed`. */
function currentOf(current: Current): CurrentLine {
  var says = current.says || null;
  var parts = [
    "Phase " + current.id + (current.title ? ": " + current.title : ""),
    current.split && current.total
      ? progress(current.done, current.total, "task")
      : null,
    says && says.text,
  ];
  return {
    text: parts.filter(Boolean).join(", "),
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
  return {
    open: nextFirst(open, plan),
    completed: completed,
    completedLabel: counted(completed.length, "completed phase"),
  };
}

function mark(kind: MarkKind, words: string): Mark {
  return { kind: kind, sign: SIGNS[kind], text: words };
}

/* The mark of a phase or a task. Without a sentence, as from an earlier server, its status is
   shown as written. */
function stepMark(step: Step): Mark {
  var says = step.says;
  if (!says)
    return mark(
      "other",
      step.status ? step.status.replace(/_/g, " ") : "no status",
    );
  var known = Object.prototype.hasOwnProperty.call(SIGNS, says.mark);
  return mark(known ? (says.mark as MarkKind) : "other", says.text);
}

function address(url: string): string {
  return url.replace(/\/+$/, "");
}

/* The session's `pr` item with the phase's address, or null. Where several have it, one that was
   not dropped. */
function prItem(phase: Phase, items: unknown): StoredItem | null {
  if (!phase.prUrl || !Array.isArray(items)) return null;
  var wanted = address(phase.prUrl);
  var matching: StoredItem[] = items.filter(function (item: unknown) {
    return (
      isRecord(item) &&
      item.kind === "pr" &&
      isText(item.url) &&
      address(item.url) === wanted
    );
  });
  var kept = matching.filter(function (item) {
    return item.status !== "dropped";
  });
  return kept[0] || matching[0] || null;
}

/* A plan's address may be `http` as well as `https`. `prState` and `checks` are as the item holds
   them, and null without an item. */
function pullRequest(phase: Phase, items: unknown): PullRequest | null {
  if (!phase.prUrl) return null;
  var item = prItem(phase, items);
  var parts = PULL_URL.exec(phase.prUrl);
  return {
    label: parts ? parts[1] + "#" + parts[2] : phase.prUrl,
    href: /^https?:\/\//.test(phase.prUrl) ? phase.prUrl : null,
    prState: item && isText(item.prState) ? item.prState : null,
    checks: item && isText(item.checks) ? item.checks : null,
    finished: ItemRules.isFinishedPr(item),
  };
}

function commitLink(url: string | null | undefined): CommitLink | null {
  var parts = url ? COMMIT_URL.exec(url) : null;
  return parts
    ? { label: parts[1] + "@" + parts[2].slice(0, 7), href: url as string }
    : null;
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

function timesOf(step: Step, finished: boolean): Times {
  return {
    started: isInProgress(step) ? readable(step.startedAt) : null,
    finished: finished ? readable(step.completedAt) : null,
    ran: finished ? duration(step.startedAt, step.completedAt) : null,
  };
}

function taskRows(phaseKey: string, tasks: Task[], folds: Folds): TaskRow[] {
  var keyPart = keyParts();
  return tasks.map(function (task) {
    var key = phaseKey + "/task/" + keyPart(task.id);
    var foldable = !!task.description;
    var open = foldable && folds.open(key, false);
    return {
      key: key,
      kind: "task",
      foldable: foldable,
      open: open,
      defaultOpen: false,
      mark: stepMark(task),
      id: task.id,
      title: task.title || "",
      type: task.type !== "implementation" ? task.type || null : null,
      model: task.model || null,
      outcome: task.outcome ? task.outcome.replace(/_/g, " ") : null,
      decision: task.decision || null,
      ...timesOf(task, isCompleted(task)),
      description: open ? task.description || null : null,
    };
  });
}

/* The rows below the section's line, in order, for an unfolded section: `plan` is null until it
   has arrived, `folds` says what is unfolded (`folds.open(key, byDefault)`), `items` are the
   session's. A row holds all it shows. A row that can be folded has `foldable`, `open` and
   `defaultOpen`, and its `key` is its fold key. */
function rows(plan: Plan | null, folds: Folds, items: unknown): Row[] {
  if (!plan)
    return [{ key: "loading", kind: "loading", text: "Loading the plan" }];

  var keyPart = keyParts();
  var keys = new Map(
    plan.phases.map(function (phase): [Phase, string] {
      return [phase, "phase/" + keyPart(phase.id)];
    }),
  );
  var first = plan.phases.find(isInProgress);

  function phaseRows(phase: Phase): Row[] {
    var key = keys.get(phase) as string;
    var tasks = phase.tasks || [];
    var foldable = tasks.length > 0 || !!phase.description;
    var defaultOpen = phase === first;
    var open = foldable && folds.open(key, defaultOpen);
    var pr = pullRequest(phase, items);
    var row: PhaseRow = {
      key: key,
      kind: "phase",
      foldable: foldable,
      open: open,
      defaultOpen: defaultOpen,
      mark: stepMark(phase),
      id: phase.id,
      title: phase.title || "",
      tasks: taskCountText(phase),
      pr: pr,
      branch: pr ? null : phase.branch || null,
      commit: pr ? null : commitLink(phase.commitUrl),
      leftOut: leftOutText(phase.leftOut),
      /* The sentence of a phase whose file cannot be read is the problem itself. */
      problem: phase.says ? null : phase.problem || null,
      problemSince: phase.problemSince || null,
      readAt: phase.readAt || null,
      splitStarted: readable(phase.splitStartedAt),
      ...timesOf(phase, isFinished(phase)),
      changed: isInProgress(phase) ? phase.changed || null : null,
      description: open ? phase.description || null : null,
    };
    return open ? [row, ...taskRows(key, tasks, folds)] : [row];
  }

  var grouped = groups(plan);
  var result = grouped.open.flatMap(phaseRows);
  if (!grouped.completed.length) return result;
  var open = folds.open(COMPLETED, false);
  result.push({
    key: COMPLETED,
    kind: "completed",
    foldable: true,
    open: open,
    defaultOpen: false,
    label: grouped.completedLabel,
  });
  return open ? result.concat(grouped.completed.flatMap(phaseRows)) : result;
}

export {
  isSummary,
  isPlan,
  lineOf,
  groups,
  taskCountText,
  leftOutText,
  stepMark,
  prItem,
  rows,
};
