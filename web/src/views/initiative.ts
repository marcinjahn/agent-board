/* The initiative: the plan that a session works on, read by the server from the planning files. Its
   rules are in `initiative-section.ts`; this is how they fill the place Initiative. */

import { h } from "preact";
import type { JSX, VNode } from "preact";

import { StepRow } from "../components/step-row.tsx";
import * as InitiativeSection from "../rules/initiative-section.ts";
import type { CurrentRow, Line, Plan } from "../rules/initiative-section.ts";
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
  var line = InitiativeSection.lineOf(summary);
  var plan = InitiativeSection.planOf(summary, detail);
  return {
    title: line.slug,
    kind: "Initiative",
    count: line.phases,
    progress: line.progress,
    empty: "No phases in the plan",
    notes: notesOf(line, plan),
    rows: InitiativeSection.rows(summary, plan, folds).map(function (row) {
      return Object.assign({}, row, { rowMark: Views.rowMark(row) });
    }),
  };
}

function notesOf(line: Line, plan: Plan | null): Note[] {
  var problem = line.problem;
  var leftOut = plan && InitiativeSection.leftOutText(plan.leftOut);
  return [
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

function draw(row: Row, tools: StepTools): JSX.Element {
  if (row.kind === "loading")
    return tools.element("p", { class: "empty", text: row.text });
  if (row.kind === "current") return current(row, tools);
  if (row.kind === "completed")
    return tools.group({ open: row.open }, "Completed", row.count);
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

/* The time of the last change stands behind the sentence where both fit whole, else under it. */
function current(row: CurrentRow, tools: StepTools): VNode {
  var changed = row.changed && tools.time(row.changed);
  return tools.element(
    "div",
    { class: "plan-current" },
    tools.element("p", { class: "plan-about", text: row.about }),
    row.sentence || changed
      ? tools.element(
          "p",
          { class: "plan-says" },
          row.sentence
            ? tools.element("span", {
                class: row.tone ? "plan-sentence " + row.tone : "plan-sentence",
                text: row.sentence,
              })
            : null,
          changed
            ? tools.element(
                "span",
                { class: "plan-changed" },
                (row.sentence ? " · " : "") + "files last changed ",
                changed,
              )
            : null,
        )
      : null,
  );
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
