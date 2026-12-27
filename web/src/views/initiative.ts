/* The initiative section: the plan of the initiative a session works on, read by the server from the
   planning files. Its rules are in `initiative-section.ts`; this is how they fill a custom view. */

import type { VNode } from "preact";

import * as InitiativeSection from "../rules/initiative-section.ts";
import type {
  CurrentLine,
  Line,
  Mark,
  MarkKind,
  PhaseRow,
  Plan,
  PullRequest,
  TaskRow,
  Times,
} from "../rules/initiative-section.ts";
import * as Views from "../views.ts";
import type {
  Child,
  Folds,
  Note,
  Tone,
  ViewModel,
  ViewModule,
  ViewSession,
  ViewTools,
} from "../views.ts";

type Summary = { initiative: InitiativeSection.Summary; items: unknown };

type Row = InitiativeSection.Row & { rowMark: string };

var STEP_TONE: Partial<Record<MarkKind, Tone>> = {
  done: "ok",
  running: "accent",
  waiting: "warn",
  warn: "warn",
};

function summary(session: ViewSession): Summary | null {
  if (!InitiativeSection.isSummary(session.initiative)) return null;
  return { initiative: session.initiative, items: session.items };
}

/* A plan of another slug is that of a directory the session named before. */
function planOf(summary: Summary, detail: unknown): Plan | null {
  return InitiativeSection.isPlan(detail) &&
    detail.slug === summary.initiative.slug
    ? detail
    : null;
}

function model(
  summary: Summary,
  detail: unknown,
  folds: Folds,
): ViewModel<Row> {
  var line = InitiativeSection.lineOf(summary.initiative);
  var plan = planOf(summary, detail);
  return {
    title: line.slug,
    kind: "Initiative",
    count: line.phases,
    progress: line.progress,
    empty: "No phases in the plan",
    notes: notesOf(line, plan),
    rows: InitiativeSection.rows(plan, folds, summary.items).map(function (
      row,
    ) {
      return Object.assign({}, row, { rowMark: Views.rowMark(row) });
    }),
  };
}

function notesOf(line: Line, plan: Plan | null): Note[] {
  var problem = line.problem;
  var leftOut = plan && InitiativeSection.leftOutText(plan.leftOut);
  return [
    line.current && currentNote(line.current),
    line.more,
    problem && { text: problem.reason, tone: "warn", since: problem.since },
    problem &&
      problem.readAt && {
        text: "shows the reading of",
        tone: "warn",
        since: problem.readAt,
      },
    leftOut && { text: leftOut, tone: "warn" },
  ].filter(Boolean) as Note[];
}

function currentNote(current: CurrentLine): Note {
  return {
    text: current.text + (current.changed ? ", files last changed" : ""),
    tone: current.tone,
    since: current.changed,
  };
}

function draw(row: Row, tools: ViewTools): VNode {
  if (row.kind === "loading")
    return tools.row(
      {},
      tools.element("span", { class: "empty", text: row.text }),
    );
  if (row.kind === "completed")
    return tools.group({ open: row.open, past: true }, row.label, row.count);
  if (row.kind === "phase")
    return tools.row(
      foldOf(row),
      stepName("Phase", row, tools),
      phaseFacts(row, tools),
    );
  return tools.row(
    { ...foldOf(row), nested: true },
    stepName("Task", row, tools),
    taskFacts(row, tools),
  );
}

function foldOf(row: { foldable: boolean; open: boolean }) {
  return { foldable: row.foldable, open: row.open };
}

/* The name of a phase's or a task's row, as running text: a title that wraps goes on below the
   number, so the box takes room of the first line alone. */
function stepName(
  word: "Phase" | "Task",
  row: { id: string; title: string },
  tools: ViewTools,
): VNode {
  return tools.element(
    "span",
    { class: "step-name" },
    stepNumber(word, row.id, tools),
    " ",
    title(row.title, tools),
  );
}

/* The number in its box. The word is for assistive technology alone, to which the number by itself
   would not say what it counts. */
function stepNumber(
  word: "Phase" | "Task",
  id: string,
  tools: ViewTools,
): VNode {
  return tools.element(
    "span",
    { class: "step-number" },
    tools.element("span", { class: "visually-hidden", text: word + " " }),
    id,
  );
}

function title(text: string, tools: ViewTools): VNode {
  return tools.element("span", { class: "title", text: text });
}

function hint(text: string | null, tools: ViewTools): VNode | null {
  return text ? tools.element("span", { class: "hint", text: text }) : null;
}

/* A hint that ends in a time, or in what stands `after` it. */
function timed(
  text: string,
  time: string | null,
  tools: ViewTools,
  after: string | null = null,
): VNode | null {
  return time
    ? tools.element(
        "span",
        { class: "hint", text: text + " " },
        tools.time(time),
        after,
      )
    : null;
}

function times(row: Times, tools: ViewTools): Child[] {
  return [
    timed("started", row.started, tools),
    timed("finished", row.finished, tools, row.ran && ", ran " + row.ran),
  ];
}

function description(text: string | null, tools: ViewTools): VNode | null {
  return text ? tools.element("p", { class: "hint", text: text }) : null;
}

function phaseFacts(row: PhaseRow, tools: ViewTools): Child[] {
  return [
    stepChip(row.mark, tools),
    hint(row.tasks, tools),
    row.pr ? pullRequest(row.pr, tools) : null,
    row.branch
      ? tools.element("span", { class: "ref", text: row.branch })
      : null,
    row.commit ? reference(row.commit, tools) : null,
    hint(row.leftOut, tools),
    row.problem
      ? tools.element("span", { class: "hint warn", text: row.problem })
      : null,
    timed("first seen", row.problemSince, tools),
    timed("shows the reading of", row.readAt, tools),
    timed("split started", row.splitStarted, tools),
    times(row, tools),
    timed("files last changed", row.changed, tools),
    description(row.description, tools),
  ];
}

function taskFacts(row: TaskRow, tools: ViewTools): Child[] {
  var about = [row.type, row.model, row.outcome, row.decision];
  return [
    stepChip(row.mark, tools),
    hint(about.filter(Boolean).join(", "), tools),
    times(row, tools),
    description(row.description, tools),
  ];
}

function stepChip(mark: Mark, tools: ViewTools): VNode {
  return tools.chip(STEP_TONE[mark.kind], mark.text, mark.sign);
}

function reference(
  target: { href: string | null; label: string },
  tools: ViewTools,
): VNode {
  return tools.element(
    "span",
    { class: "ref" },
    tools.link(target.href, target.label),
  );
}

function pullRequest(pr: PullRequest, tools: ViewTools): Child[] {
  return [
    reference(pr, tools),
    pr.prState
      ? tools.pullRequestChips(pr.prState, pr.checks, pr.finished)
      : null,
  ];
}

export default {
  name: "initiative",
  folds: "agent-board.initiative-folds",
  startsFolded: true,
  foldScope: function (summary) {
    return summary.initiative.slug;
  },
  summary: summary,
  detail: {
    url: function (session) {
      return "sessions/" + encodeURIComponent(session.id) + "/initiative";
    },
    stamp: function (summary) {
      return summary.initiative.stamp;
    },
  },
  model: model,
  draw: draw,
} satisfies ViewModule<Summary, unknown, Row>;
