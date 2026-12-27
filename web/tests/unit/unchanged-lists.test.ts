/* What the lists say again as the very same object, by which a draw leaves a row as it is. */

import assert from "node:assert";
import { beforeEach, test } from "vitest";

import { readLists } from "../../src/decisions-lists.ts";
import type { ItemEntry, ListsSnapshot } from "../../src/decisions-lists.ts";
import type { Item, Session } from "../../src/payloads.ts";
import * as BoardStore from "../../src/stores/board.ts";
import * as RowStore from "../../src/stores/rows.ts";
import * as SelectionStore from "../../src/stores/selection.ts";

const ITEMS: Item[] = [
  { id: "first", kind: "action", status: "open", title: "First" },
  { id: "second", kind: "action", status: "open", title: "Second" },
  {
    id: "report",
    kind: "report",
    status: "open",
    title: "Report",
    body: "Body",
    createdAt: "2026-01-01T10:00:00Z",
    seq: 1,
  },
  { id: "done", kind: "action", status: "done", title: "Done" },
];

function session(id: string): Session {
  return { id, needsYou: 0, live: true, controllable: false, items: [] };
}

type Before = { shown?: ListsSnapshot; hidden?: ListsSnapshot };

/* The lists of a board that was read anew, so none of its objects is one of an earlier board. */
function lists(items: Item[], before: Before = {}, sid = "s"): ListsSnapshot {
  const read = structuredClone(items);
  BoardStore.sessions.value = [session(sid)];
  BoardStore.itemsBy.value = { [sid]: read };
  SelectionStore.sid.value = sid;
  SelectionStore.items.value = read;
  return readLists(session(sid), before.shown ?? null, before.hidden ?? null);
}

function withChanged(id: string, change: Partial<Item>): Item[] {
  return ITEMS.map((item) => (item.id === id ? { ...item, ...change } : item));
}

function rowOf(shown: ListsSnapshot, id: string): ItemEntry | undefined {
  return [
    ...shown.items.groups,
    ...(shown.reports ? [shown.reports.group] : []),
    ...shown.finished,
  ]
    .flatMap(({ rows }) => rows)
    .find((row) => "item" in row && row.item.id === id);
}

function same(before: ListsSnapshot, after: ListsSnapshot): string[] {
  return ITEMS.map(({ id }) => id).filter(
    (id) => rowOf(before, id) === rowOf(after, id),
  );
}

beforeEach(() => {
  SelectionStore.query.value = "";
  RowStore.editing.value = {};
});

test("a board that says the same gives the same sections, groups and rows", () => {
  const before = lists(ITEMS);
  const after = lists(ITEMS, { shown: before });
  assert.strictEqual(after.items, before.items);
  assert.strictEqual(after.reports, before.reports);
  assert.strictEqual(after.finished, before.finished);
  assert.strictEqual(after.views, before.views);
  assert.strictEqual(after.search, before.search);
});

test("a changed item gives another row for itself alone, and another group and section around it", () => {
  const before = lists(ITEMS);
  const after = lists(withChanged("second", { title: "Second, reworded" }), {
    shown: before,
  });
  assert.deepStrictEqual(same(before, after), ["first", "report", "done"]);
  assert.notStrictEqual(after.items, before.items);
  assert.strictEqual(after.items.head, before.items.head);
  assert.strictEqual(after.reports, before.reports);
  assert.strictEqual(after.finished, before.finished);
});

test("a report written again gives another row, also with the same words", () => {
  const before = lists(ITEMS);
  for (const change of [{ seq: 2 }, { createdAt: "2026-01-02T10:00:00Z" }])
    assert.deepStrictEqual(
      same(before, lists(withChanged("report", change), { shown: before })),
      ["first", "second", "done"],
    );
});

test("a row with another number is another row", () => {
  const before = lists(ITEMS);
  const after = lists(ITEMS.slice(1), { shown: before });
  assert.strictEqual(rowOf(after, "second")?.number, 1);
  assert.notStrictEqual(rowOf(after, "second"), rowOf(before, "second"));
});

test("hidden lists come back with their rows, as lists that come on screen", () => {
  const hidden = lists(ITEMS);
  const after = lists(ITEMS, { hidden });
  assert.notStrictEqual(after.shownAs, hidden.shownAs);
  assert.strictEqual(after.items, hidden.items);
});

test("nothing is taken over from the lists of another session", () => {
  const before = lists(ITEMS);
  for (const other of [{ shown: before }, { hidden: before }]) {
    const after = lists(ITEMS, other, "t");
    assert.notStrictEqual(after.shownAs, before.shownAs);
    assert.deepStrictEqual(same(before, after), []);
  }
});
