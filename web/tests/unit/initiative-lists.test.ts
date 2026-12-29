/* Which phases and tasks of the initiative the lists have in sight, and which one is open by
   itself. */

import assert from "node:assert";
import { beforeEach, test } from "vitest";

import { readLists } from "../../src/overview-lists.ts";
import type { ListsSnapshot } from "../../src/overview-lists.ts";
import type { Session } from "../../src/payloads.ts";
import type { Phase } from "../../src/rules/initiative-section.ts";
import * as BoardStore from "../../src/stores/board.ts";
import * as OpenedStore from "../../src/stores/opened.ts";
import * as Remembered from "../../src/stores/remembered.ts";
import * as SelectionStore from "../../src/stores/selection.ts";
import initiativeView from "../../src/views/initiative.ts";
import { register } from "../../src/views.ts";

register(initiativeView);

const FRAME = "s/view/initiative";

const SESSION: Session = {
  id: "s",
  needsYou: 0,
  live: true,
  controllable: false,
  items: [],
  views: ["initiative"],
  initiative: {
    slug: "made-up",
    stamp: "1",
    total: 3,
    counts: { completed: 2, in_progress: 1 },
    current: null,
    currentCount: 0,
    problem: null,
  },
};

const PHASES: Phase[] = [
  { id: "1", title: "Sort", status: "completed" },
  { id: "2", title: "Label", status: "completed" },
  {
    id: "3",
    title: "Scan",
    status: "in_progress",
    tasks: [{ id: "1", title: "Scan the front", status: "pending" }],
  },
];

function hold(phases: Phase[]): void {
  const detail = { slug: "made-up", stamp: "1", phases };
  BoardStore.details.value = {
    [FRAME]: { sid: "s", view: initiativeView, askedFor: "1", detail },
  };
}

const lists = (shown: ListsSnapshot | null = null) => readLists(SESSION, shown);

const rowKeys = () =>
  lists().initiative!.rows.map(({ key }) => key.slice(FRAME.length + 1));

function open(key: string): void {
  const row = { sid: "s", kind: "step", key: `${FRAME}/${key}` } as const;
  OpenedStore.opened.value = { ...row, hasEntry: false };
}

function openedTitle(): string | null {
  const { opened } = lists();
  return opened?.kind === "step" ? opened.step.title : null;
}

beforeEach(() => {
  BoardStore.sessions.value = [SESSION];
  BoardStore.itemsBy.value = { s: [] };
  BoardStore.detailFailures.value = {};
  SelectionStore.sid.value = "s";
  SelectionStore.items.value = [];
  SelectionStore.place.value = "initiative";
  Remembered.folds.value = {};
  OpenedStore.opened.value = null;
  hold(PHASES);
});

test("the completed phases are counted, and in sight only once they are unfolded", () => {
  assert.deepStrictEqual(rowKeys(), ["phase/3", "phase/3/task/1"]);
  const end = { key: "completed", count: 2 };
  assert.deepStrictEqual(lists().initiative!.end, { ...end, open: false });

  Remembered.folds.value = { initiative: [["made-up", { completed: true }]] };
  assert.deepStrictEqual(rowKeys(), [
    "phase/3",
    "phase/3/task/1",
    "phase/2",
    "phase/1",
  ]);
  assert.deepStrictEqual(lists().initiative!.end, { ...end, open: true });
});

const headFigures = () =>
  lists().initiative!.head.figures?.map(({ label, value }) => [label, value]);

test("the head counts what the groups of the drawn plan hold", () => {
  const { head, end } = lists().initiative!;
  assert.strictEqual(head.count, "2 of 3 completed");
  assert.strictEqual(end!.count, 2);
  assert.deepStrictEqual(headFigures(), [
    ["Waiting for you", 0],
    ["In work", 1],
    ["To come", 0],
  ]);
});

test("the head has the server's figures while the plan is not there", () => {
  const groups = { waiting: 0, work: 1, next: 0, completed: 2 };
  const initiative = { ...SESSION.initiative!, groups };
  BoardStore.sessions.value = [{ ...SESSION, initiative }];
  BoardStore.details.value = {};
  const shown = readLists(BoardStore.sessions.value[0]!, null).initiative!;
  assert.strictEqual(shown.head.count, "2 of 3 completed");
  assert.deepStrictEqual(
    shown.head.figures!.map(({ value }) => value),
    [0, 1, 0],
  );
});

test("a plan without completed phases has no folded end", () => {
  hold(PHASES.slice(2));
  assert.strictEqual(lists().initiative!.end, null);
});

test("why the plan could not be fetched is said only while there is none to show", () => {
  BoardStore.detailFailures.value = { [FRAME]: "The board is away." };
  assert.strictEqual(lists().initiative!.failure, null);
  BoardStore.details.value = {};
  assert.strictEqual(lists().initiative!.failure, "The board is away.");
});

test("a phase and a task are open by themselves, folded away or not", () => {
  for (const [key, title] of [
    ["phase/3", "Scan"],
    ["phase/3/task/1", "Scan the front"],
    ["phase/1", "Sort"],
  ]) {
    open(key);
    assert.strictEqual(openedTitle(), title);
  }
});

test("an open step follows the plan, and is no longer open once the plan is without it", () => {
  open("phase/3/task/1");
  const before = lists();
  assert.strictEqual(lists(before).opened, before.opened);

  hold([
    {
      ...PHASES[2],
      tasks: [{ id: "1", title: "Scan both", status: "pending" }],
    },
  ]);
  assert.strictEqual(openedTitle(), "Scan both");

  hold([{ ...PHASES[2], tasks: [] }]);
  assert.strictEqual(lists(before).opened, null);
});

test("a step is open at the place Initiative alone", () => {
  open("phase/3");
  SelectionStore.place.value = "items";
  assert.strictEqual(lists().opened, null);
});
