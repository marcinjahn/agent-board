import assert from "node:assert";
import { test } from "vitest";

import type { Item } from "../../src/payloads.ts";
import type { Delivery } from "../../src/rules/item-rules.ts";
import * as Views from "../../src/views.ts";
import type { FoldMemory, ViewSession, ViewTools } from "../../src/views.ts";
import view from "../../src/views/deployments.ts";

type Shown = Partial<ViewSession> & { terms?: string[]; memory?: FoldMemory };

/* Any row below the head. */
type Row = {
  key: string;
  itemId?: string;
  label?: string;
  number?: number | string;
  chip?: [tone: string, text: string];
  delivery?: Delivery | null;
  text?: string;
};

function deploy(id: string, more: Partial<Item> = {}): Item {
  return {
    id,
    kind: "deploy",
    status: "open",
    deployState: "queued",
    title: "Title of " + id,
    ...more,
  };
}

function framed(
  items: Item[],
  { terms = [], memory = [], ...session }: Shown = {},
) {
  return Views.framed(view, {
    session: { id: "hub", items, ...session },
    detail: null,
    memory,
    terms,
  });
}

function rowsOf(items: Item[], shown?: Shown): Row[] {
  return framed(items, shown)!.rows.slice(1);
}

const places = (rows: Row[]) =>
  rows.map((row) => [row.itemId || row.label, row.number]);

const MIXED = [
  deploy("late", { order: 2 }),
  deploy("old", {
    status: "done",
    deployState: "succeeded",
    resolvedAt: "2026-01-01T10:00:00Z",
  }),
  deploy("early", { order: 1, deployState: "failed" }),
  deploy("called-off", { order: 3, deployState: "cancelled" }),
  deploy("dropped", { status: "dropped", deployState: "cancelled" }),
  deploy("new", {
    status: "done",
    deployState: "succeeded",
    resolvedAt: "2026-01-02T10:00:00Z",
  }),
  { id: "action", kind: "action", status: "open" },
];

test("unfinished rows stand in order, the finished ones below their row", () => {
  assert.deepStrictEqual(places(rowsOf(MIXED)), [
    ["early", 1],
    ["late", 2],
    ["called-off", 3],
    ["Deployed", undefined],
    ["new", "✓"],
    ["old", "✓"],
  ]);
});

test("the finished rows are drawn below an open group with their number", () => {
  const group = view.model(view.summary({ id: "hub", items: MIXED })!, null, Views.folds({})).rows[3];
  const tools = {
    group: (...args: unknown[]) => args,
  } as unknown as ViewTools;

  assert.deepStrictEqual(view.draw(group, tools), [{ open: true }, "Deployed", 2]);
});

test("the head counts the unfinished rows", () => {
  assert.strictEqual(framed(MIXED)!.rows[0].count, 3);
});

test("a folded group hides the finished rows", () => {
  const memory: FoldMemory = [["hub", { finished: false }]];

  const rows = rowsOf(MIXED, { memory });

  assert.deepStrictEqual(places(rows).at(-1), ["Deployed", undefined]);
});

test("a search keeps the numbers, finds folded rows and drops the group row", () => {
  const memory: FoldMemory = [["hub", { finished: false }]];

  assert.deepStrictEqual(
    places(rowsOf(MIXED, { memory, terms: ["title", "late"] })),
    [["late", 2]],
  );
  assert.deepStrictEqual(places(rowsOf(MIXED, { memory, terms: ["new"] })), [
    ["new", "✓"],
  ]);
  assert.strictEqual(framed(MIXED, { terms: ["deployed"] }), null);
});

test("a search looks through what a row does not draw", () => {
  const items = [deploy("a", { why: "Because", runs: [{ stage: "Canary" }] })];

  assert.strictEqual(rowsOf(items, { terms: ["because", "canary"] }).length, 1);
});

test("without rows the view says so", () => {
  assert.deepStrictEqual(
    rowsOf([]).map((row) => row.text),
    ["No deployments yet"],
  );
});

test("an unknown state is shown as its text", () => {
  for (const [deployState, text] of [
    ["paused", "paused"],
    ["toString", "toString"],
    [undefined, "Unknown"],
  ]) {
    const [row] = rowsOf([deploy("a", { deployState })]);

    assert.deepStrictEqual(row.chip, ["", text]);
  }
});

test("only a requested row says how the request is delivered", () => {
  const session = { live: true };
  const [requested, queued] = rowsOf(
    [
      deploy("a", {
        order: 1,
        deployState: "requested",
        pending: true,
        typed: "failed",
      }),
      deploy("b", { order: 2, typed: "delivered" }),
    ],
    session,
  );

  assert.strictEqual(requested.delivery!.text, "Could not deliver.");
  assert.strictEqual(requested.delivery!.sendAgain, true);
  assert.strictEqual(queued.delivery, null);
});
