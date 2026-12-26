/* Deployments: the rows a deploy hub writes for the pull requests and workflow runs it takes through
   a deployment. Each row is an item of kind `deploy`; this is how they fill a custom view. */

import type { VNode } from "preact";

import type { Item } from "../payloads.ts";
import * as ItemRules from "../rules/item-rules.ts";
import type { Delivery } from "../rules/item-rules.ts";
import * as Views from "../views.ts";
import type {
  Folds,
  Tone,
  Unmarked,
  ViewModel,
  ViewModule,
  ViewSession,
  ViewTools,
} from "../views.ts";

type Fields = Record<string, unknown>;

type Summary = { session: ViewSession; items: Item[] };

type Chip = [tone: Tone, text: string];

type Run = { href: string; label: string; chip: Chip | null; stage: string };

type DeploymentRow = {
  key: string;
  rowMark: string;
  itemId: string;
  number: number | string;
  gone: boolean;
  ref: string;
  href: string | null;
  chip: Chip;
  title: string;
  runs: Run[];
  note: string;
  delivery: Delivery | null;
  searched?: string;
};

type FinishedRow = {
  key: string;
  rowMark: string;
  itemId?: undefined;
  searched?: undefined;
  label: string;
  foldable: boolean;
  open: boolean;
  defaultOpen: boolean;
};

type Row = DeploymentRow | FinishedRow;

var DEPLOY_STATE: Record<string, Chip> = {
  requested: ["", "Requested"],
  queued: ["", "Queued"],
  merging: ["accent", "Merging"],
  deploying: ["warn", "Deploying"],
  needs_you: ["bad", "Needs you"],
  succeeded: ["ok", "Deployed"],
  failed: ["bad", "Failed"],
  cancelled: ["", "Cancelled"],
};
var RUN_STATE: Record<string, Chip> = {
  queued: ["", "Queued"],
  running: ["warn", "Running"],
  waiting_approval: ["accent", "Awaiting approval"],
  succeeded: ["ok", "Succeeded"],
  failed: ["bad", "Failed"],
  cancelled: ["", "Cancelled"],
};
var FINISHED_KEY = "finished";
var ITEM_KIND = "deploy";

function isRecord(value: unknown): value is Fields {
  return !!value && typeof value === "object";
}

function str(value: unknown): string {
  return value == null || typeof value === "object" ? "" : String(value);
}

function webAddress(value: unknown): string | null {
  return typeof value === "string" && value.indexOf("https://") === 0
    ? value
    : null;
}

/* The tone and text of a state's chip. A state that is not known is shown as it is written. */
function chipOf(states: Record<string, Chip>, state: unknown): Chip | null {
  if (Object.prototype.hasOwnProperty.call(states, str(state)))
    return states[str(state)];
  return str(state) ? ["", str(state)] : null;
}

function isDeployed(item: Item): boolean {
  return item.deployState === "succeeded" || item.status === "done";
}

function summary(session: ViewSession): Summary | null {
  if (!Array.isArray(session.items)) return null;
  return {
    session: session,
    items: session.items.filter(function (item) {
      return (
        isRecord(item) && item.kind === ITEM_KIND && item.status !== "dropped"
      );
    }),
  };
}

function runRows(runs: unknown): Run[] {
  return (Array.isArray(runs) ? runs : [])
    .filter(function (run: unknown) {
      return isRecord(run) && webAddress(run.url);
    })
    .map(function (run: Fields) {
      return {
        href: run.url as string,
        label: str(run.label) || "Workflow run",
        chip: chipOf(RUN_STATE, run.state),
        stage: str(run.stage),
      };
    });
}

/* `number` is what stands before the row: its place among the unfinished ones, or a tick. */
function itemModel(
  item: Item,
  number: number | string,
  session: ViewSession,
): DeploymentRow {
  var row: Unmarked<DeploymentRow> = {
    key: "item/" + str(item.id),
    itemId: item.id,
    number: number,
    gone: isDeployed(item) || item.deployState === "cancelled",
    ref: ItemRules.pullRef(item),
    href: webAddress(item.url),
    chip: chipOf(DEPLOY_STATE, item.deployState) || ["", "Unknown"],
    title: str(item.title),
    runs: runRows(item.runs),
    note: ItemRules.freeText(item.note),
    delivery: ItemRules.requestDelivery(item, session),
  };
  row.rowMark = Views.rowMark(row);
  /* What a search looks through is more than the row draws, so it is no part of the mark. */
  row.searched = ItemRules.searchText(item);
  return row as DeploymentRow;
}

function finishedGroup(count: number, folds: Folds): FinishedRow {
  var row: Unmarked<FinishedRow> = {
    key: FINISHED_KEY,
    label: count + " deployed",
    foldable: true,
    open: folds.open(FINISHED_KEY, true),
    defaultOpen: true,
  };
  row.rowMark = Views.rowMark(row);
  return row as FinishedRow;
}

function model(
  summary: Summary,
  detail: unknown,
  folds: Folds,
): ViewModel<Row> {
  function rowOf(item: Item, number: number | string): DeploymentRow {
    return itemModel(item, number, summary.session);
  }
  var unfinished = summary.items
    .filter(function (item) {
      return !isDeployed(item);
    })
    .sort(ItemRules.byOrder);
  var finished = summary.items.filter(isDeployed).sort(function (a, b) {
    return ItemRules.finishedAt(b).localeCompare(ItemRules.finishedAt(a));
  });
  var rows: Row[] = unfinished.map(function (item, index) {
    return rowOf(item, index + 1);
  });
  if (finished.length) {
    var group = finishedGroup(finished.length, folds);
    rows.push(group);
    if (group.open)
      rows = rows.concat(
        finished.map(function (item) {
          return rowOf(item, "✓");
        }),
      );
  }
  return {
    title: "Deployments",
    count: unfinished.length,
    empty: "No deployments yet",
    rows: rows,
  };
}

/* The row that folds the finished ones has nothing to find, so a search leaves only the rows
   themselves. */
function search(row: Row, terms: string[]): boolean {
  return row.searched !== undefined && ItemRules.found(row.searched, terms);
}

function draw(row: Row, tools: ViewTools): VNode {
  if (row.itemId === undefined)
    return tools.row(
      { foldable: row.foldable, open: row.open },
      tools.element("span", { class: "title", text: row.label }),
    );
  return tools.itemRow(
    row.itemId,
    { number: row.number, gone: row.gone, delivery: row.delivery },
    [
      row.title
        ? tools.element("span", { class: "title", text: row.title })
        : null,
      tools.element(
        "div",
        { class: "row" },
        tools.element(
          "span",
          { class: "ref" },
          row.href ? tools.link(row.href, row.ref || "Open") : row.ref,
        ),
        tools.chip(row.chip[0], row.chip[1]),
      ),
      row.runs.length ? runList(row.runs, tools) : null,
      row.note ? tools.element("p", { class: "why", text: row.note }) : null,
    ],
  );
}

function runList(runs: Run[], tools: ViewTools): VNode {
  return tools.element(
    "ul",
    { class: "runs", "aria-label": "Workflow runs" },
    runs.map(function (run) {
      return tools.element(
        "li",
        { class: "row" },
        tools.link(run.href, run.label),
        run.chip ? tools.chip(run.chip[0], run.chip[1]) : null,
        run.stage
          ? tools.element("span", { class: "stage", text: run.stage })
          : null,
      );
    }),
  );
}

export default {
  name: "deployments",
  label: "Deploy hub",
  itemKind: ITEM_KIND,
  folds: "agent-board.deployments-folds",
  summary: summary,
  model: model,
  search: search,
  draw: draw,
} satisfies ViewModule<Summary, unknown, Row>;
