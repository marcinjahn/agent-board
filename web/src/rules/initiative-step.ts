/* The page's rules for one phase or one task of a plan, opened by itself: which facts are said of
   it, in which order, and which pull request of the session is a phase's. The texts come from
   files, so everything returned here is plain text, never markup. */

import * as InitiativeSection from "./initiative-section.ts";
import type { Mark, Phase, Plan, Task } from "./initiative-section.ts";
import * as ItemRules from "./item-rules.ts";
import type { StoredItem } from "./item-rules.ts";

export type TextFact = {
  kind: "text";
  name: string;
  text: string;
  tone: "warn" | null;
};

/* `after` goes on behind the time. */
export type TimeFact = {
  kind: "time";
  name: string;
  at: string;
  after: string | null;
};

export type LinkFact = {
  kind: "link";
  name: string;
  label: string;
  href: string | null;
};

/* `prState` and `checks` are as the session's item holds them, and null without an item. */
export type PullRequestFact = {
  kind: "pr";
  name: string;
  label: string;
  href: string | null;
  prState: string | null;
  checks: string | null;
  finished: boolean;
};

export type Fact = TextFact | TimeFact | LinkFact | PullRequestFact;

/* The one line that names a phase or a task to a session, and the control that copies it: `short` is
   what the control reads, `line` what it copies and `name` what it is called. */
export type StepReference = { short: string; line: string; name: string };

export type StepSheet = {
  word: "Phase" | "Task";
  id: string;
  /** What the server's routes know the step by: a task has both, a phase its own id alone. */
  address: { phase: string; task: string | null };
  title: string;
  reference: StepReference;
  mark: Mark;
  inProgress: boolean;
  /** Whether it has a block for what it changed: a task that has begun, a phase that is in progress
      or completed. */
  showsChanges: boolean;
  /** What came of a task. */
  result: string | null;
  facts: Fact[];
  description: string | null;
};

const PULL_URL =
  /^https?:\/\/github\.com\/([^\/?#]+\/[^\/?#]+)\/pull\/(\d+)\/?$/;
const COMMIT_URL =
  /^https:\/\/github\.com\/([^\/?#]+\/[^\/?#]+)\/commit\/([0-9a-f]{40})$/;

function address(url: string): string {
  return url.replace(/\/+$/, "");
}

function isPullRequestAt(item: unknown, wanted: string): item is StoredItem {
  const held = item as { kind?: unknown; url?: unknown } | null;
  return (
    !!held &&
    typeof held === "object" &&
    held.kind === "pr" &&
    typeof held.url === "string" &&
    address(held.url) === wanted
  );
}

/* The session's `pr` item with the phase's address, or null. Where several have it, one that was
   not dropped. */
export function prItem(phase: Phase, items: unknown): StoredItem | null {
  if (!phase.prUrl || !Array.isArray(items)) return null;
  const wanted = address(phase.prUrl);
  const matching = (items as unknown[]).filter((item): item is StoredItem =>
    isPullRequestAt(item, wanted),
  );
  const kept = matching.filter((item) => item.status !== "dropped");
  return kept[0] || matching[0] || null;
}

function textOrNull(value: unknown): string | null {
  return typeof value === "string" ? value : null;
}

/* A plan's address may be `http` as well as `https`. */
function pullRequest(phase: Phase, items: unknown): PullRequestFact | null {
  if (!phase.prUrl) return null;
  const item = prItem(phase, items);
  const parts = PULL_URL.exec(phase.prUrl);
  return {
    kind: "pr",
    name: "Pull request",
    label: parts ? parts[1] + "#" + parts[2] : phase.prUrl,
    href: /^https?:\/\//.test(phase.prUrl) ? phase.prUrl : null,
    prState: textOrNull(item?.prState),
    checks: textOrNull(item?.checks),
    finished: ItemRules.isFinishedPr(item),
  };
}

function commit(url: string | null | undefined): LinkFact | null {
  const parts = url ? COMMIT_URL.exec(url) : null;
  return parts
    ? {
        kind: "link",
        name: "Commit",
        label: parts[1] + "@" + parts[2].slice(0, 7),
        href: url as string,
      }
    : null;
}

function text(
  name: string,
  words: string | null | undefined,
  tone: "warn" | null = null,
): TextFact | null {
  return words ? { kind: "text", name, text: words, tone } : null;
}

function time(
  name: string,
  at: string | null | undefined,
  after: string | null = null,
): TimeFact | null {
  const readable = InitiativeSection.readable(at);
  return readable ? { kind: "time", name, at: readable, after } : null;
}

function finished(step: Phase | Task, isFinished: boolean): TimeFact | null {
  if (!isFinished) return null;
  return time("Finished", step.completedAt, InitiativeSection.ranText(step));
}

/* "Phase 4", or "Phases 4, 5 and 6". */
function namedPhases(ids: string[]): string {
  return ids.length > 1
    ? "Phases " + ids.slice(0, -1).join(", ") + " and " + ids[ids.length - 1]
    : "Phase " + ids.join("");
}

function phaseFacts(phase: Phase, items: unknown): (Fact | null)[] {
  const pr = pullRequest(phase, items);
  const waitsFor = phase.waitsFor || [];
  return [
    text("Waits for", waitsFor.length ? namedPhases(waitsFor) : null),
    text("Tasks", InitiativeSection.taskCountText(phase)),
    time("Started", phase.startedAt),
    finished(phase, InitiativeSection.isFinished(phase)),
    time("Split started", phase.splitStartedAt),
    time("Files last changed", phase.changed),
    pr,
    pr ? null : text("Branch", phase.branch),
    pr ? null : commit(phase.commitUrl),
    /* The sentence of a phase whose file cannot be read is the problem itself. */
    text("Problem", phase.says ? null : phase.problem, "warn"),
    time("First seen", phase.problemSince),
    time("Shows the reading of", phase.readAt),
    text("Left out", InitiativeSection.leftOutText(phase.leftOut), "warn"),
  ];
}

function taskFacts(task: Task): (Fact | null)[] {
  return [
    text("Type", task.type),
    text("Model", task.model),
    text("Outcome", task.outcome?.replace(/_/g, " ")),
    text("Decision", task.decision),
    time("Started", task.startedAt),
    finished(task, InitiativeSection.isCompleted(task)),
  ];
}

function sheetOf(step: Phase | Task, facts: (Fact | null)[]) {
  return {
    id: step.id,
    title: step.title || "",
    mark: InitiativeSection.stepMark(step),
    inProgress: InitiativeSection.isInProgress(step),
    facts: facts.filter((fact) => fact !== null),
    description: step.description || null,
  };
}

/* The texts of a plan's files may hold line breaks; what is copied is one line. */
function oneLine(words: string): string {
  return words.replace(/\s+/g, " ").trim();
}

/* The letter would run into an id that is a word. */
function shortId(letter: "P" | "T", id: string): string {
  return /^\d/.test(id) ? letter + id : id;
}

function reference(slug: string, phase: Phase, task?: Task): StepReference {
  const phaseId = oneLine(phase.id);
  const taskId = task && oneLine(task.id);
  const title = oneLine((task ?? phase).title || "");
  const short = [shortId("P", phaseId)];
  let line = "Phase " + phaseId;
  if (taskId !== undefined) {
    short.push(shortId("T", taskId));
    line += ", Task " + taskId;
  }
  if (title) line += ": " + title;
  return {
    short: short.join(" "),
    line: line + " (initiative " + oneLine(slug) + ")",
    name: `Copy a reference to this ${task ? "task" : "phase"}, to name it to its session`,
  };
}

/* What a phase asks of the user is whole only in the short words: the full sentence cuts the title
   of an item that is very long. */
function phaseMark(phase: Phase): Mark {
  const mark = InitiativeSection.stepMark(phase);
  const short = phase.says?.short;
  return mark.forUser && short ? { ...mark, text: short } : mark;
}

function phaseSheet(slug: string, phase: Phase, items: unknown): StepSheet {
  return {
    ...sheetOf(phase, phaseFacts(phase, items)),
    mark: phaseMark(phase),
    word: "Phase",
    address: { phase: phase.id, task: null },
    reference: reference(slug, phase),
    showsChanges:
      InitiativeSection.isInProgress(phase) ||
      InitiativeSection.isCompleted(phase),
    result: null,
  };
}

function taskSheet(slug: string, phase: Phase, task: Task): StepSheet {
  return {
    ...sheetOf(task, taskFacts(task)),
    word: "Task",
    address: { phase: phase.id, task: task.id },
    reference: reference(slug, phase, task),
    showsChanges: InitiativeSection.hasBegun(task),
    result: textOrNull(task.result)?.trim() || null,
  };
}

/* What is said of the phase or task whose row has `key`, or null where the plan has none. `items`
   are the session's. */
export function stepOf(
  plan: Plan,
  key: string,
  items: unknown,
): StepSheet | null {
  for (const one of InitiativeSection.keyedPhases(plan)) {
    if (one.key === key) return phaseSheet(plan.slug, one.phase, items);
    const found = one.tasks.find((task) => task.key === key);
    if (found) return taskSheet(plan.slug, one.phase, found.task);
  }
  return null;
}
