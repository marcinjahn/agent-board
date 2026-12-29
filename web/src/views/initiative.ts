/* The initiative: the plan that a session works on, read by the server from the planning files. Its
   rules are in `initiative-section.ts`; this is how they fill the place Initiative. */

import { h } from "preact";
import type { JSX } from "preact";

import { StepRow } from "../components/step-row.tsx";
import * as InitiativeSection from "../rules/initiative-section.ts";
import type { Line, Plan } from "../rules/initiative-section.ts";
import { clockText } from "../rules/time-ago.ts";
import * as Views from "../views.ts";
import type {
  Folds,
  Note,
  ViewModel,
  ViewModule,
  ViewSession,
  ViewTools,
} from "../views.ts";

type Row = InitiativeSection.Row & { rowMark: string };

/* What the page hands this module alone: `openStep` opens the phase or task of the row `key` by
   itself. */
export type StepTools = ViewTools & { openStep(key: string): void };

function summary(session: ViewSession): InitiativeSection.Summary | null {
  return InitiativeSection.isSummary(session.initiative)
    ? session.initiative
    : null;
}

function model(
  summary: InitiativeSection.Summary,
  detail: unknown,
  folds: Folds,
): ViewModel<Row> {
  var plan = InitiativeSection.planOf(summary, detail);
  var line = InitiativeSection.lineOf(summary, plan);
  return {
    title: line.slug,
    kind: "Initiative",
    count: line.count,
    progress: line.progress,
    figures: line.figures,
    empty: "No phases in the plan",
    notes: notesOf(line, plan),
    rows: InitiativeSection.rows(plan, folds).map(function (row) {
      return Object.assign({}, row, { rowMark: Views.rowMark(row) });
    }),
  };
}

/* The one warning of the head, the first that applies: what kept the plan from being read whole,
   else that phases of it warn. Their times are times of day, so that none reads as a bare age. */
function notesOf(line: Line, plan: Plan | null): Note[] {
  var unread = unreadNotes(line, plan);
  if (unread.length) return unread;
  var warned = plan && InitiativeSection.warnedText(plan);
  return warned ? [{ text: warned, tone: "warn" }] : [];
}

function unreadNotes(line: Line, plan: Plan | null): Note[] {
  var problem = line.problem;
  var since = problem && problem.since ? timeOfDay(problem.since) : "";
  var readAt = problem && problem.readAt ? timeOfDay(problem.readAt) : "";
  var leftOut = plan && InitiativeSection.leftOutText(plan.leftOut);
  return [
    problem && since ? problem.reason + " since " + since : problem?.reason,
    readAt && "shows the reading of " + readAt,
    leftOut,
  ]
    .filter(Boolean)
    .map(function (text) {
      return { text: text as string, tone: "warn" };
    });
}

function timeOfDay(at: string): string {
  return clockText(at, Date.now());
}

function draw(row: Row, tools: StepTools): JSX.Element {
  if (row.kind === "loading")
    return tools.element("p", { class: "empty", text: row.text });
  if (row.kind === "completed")
    return tools.group(
      { open: row.open },
      InitiativeSection.GROUP_LABELS.completed,
      row.count,
    );
  /* Which way a fold starts is not drawn, and the row's mark leaves it out too. */
  var { defaultOpen, ...shown } = row;
  return h(StepRow, {
    row: shown,
    time: row.age && tools.time(row.age.at),
    onOpen: function () {
      tools.openStep(row.key);
    },
  });
}

export default {
  name: "initiative",
  folds: "agent-board.initiative-folds",
  foldScope: function (summary) {
    return summary.slug;
  },
  summary: summary,
  detail: {
    url: function (session) {
      return "sessions/" + encodeURIComponent(session.id) + "/initiative";
    },
    stamp: function (summary) {
      return summary.stamp;
    },
  },
  model: model,
  draw: draw,
} satisfies ViewModule<InitiativeSection.Summary, unknown, Row>;
