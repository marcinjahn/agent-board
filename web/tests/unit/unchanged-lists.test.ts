/* What the lists say again as the very same object, by which a draw leaves a row as it is, and how the
   places of the Overview are told apart. */

import assert from "node:assert";
import { beforeEach, test } from "vitest";

import {
  outlineOf,
  readLists,
  withItemAnew,
  withTakenBack,
} from "../../src/overview-lists.ts";
import type {
  ItemEntry,
  ItemsPart,
  ListsSnapshot,
} from "../../src/overview-lists.ts";
import type { InitiativeSummary, Item, Session } from "../../src/payloads.ts";
import { rowsOf } from "../../src/rules/list-outline.ts";
import * as BoardStore from "../../src/stores/board.ts";
import * as RowStore from "../../src/stores/rows.ts";
import * as SelectionStore from "../../src/stores/selection.ts";
import initiativeView from "../../src/views/initiative.ts";
import { register } from "../../src/views.ts";

register(initiativeView);

const INITIATIVE: InitiativeSummary = {
  slug: "made-up",
  stamp: "1",
  total: 2,
  counts: { completed: 1, pending: 1 },
  current: null,
  currentCount: 0,
  problem: null,
};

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
  return listsOf(session(sid), items, before);
}

function listsOf(
  shown: Session,
  items: Item[],
  before: Before = {},
): ListsSnapshot {
  const read = structuredClone(items);
  BoardStore.sessions.value = [shown];
  BoardStore.itemsBy.value = { [shown.id]: read };
  SelectionStore.sid.value = shown.id;
  SelectionStore.items.value = read;
  return readLists(shown, before.shown ?? null, before.hidden ?? null);
}

function withInitiative(change: Partial<InitiativeSummary> = {}): Session {
  return {
    ...session("s"),
    views: ["initiative"],
    initiative: { ...INITIATIVE, ...change },
  };
}

function withChanged(id: string, change: Partial<Item>): Item[] {
  return ITEMS.map((item) => (item.id === id ? { ...item, ...change } : item));
}

function partOf(shown: ListsSnapshot, key: string): ItemsPart | undefined {
  return shown.parts.find((part) => part.key === key);
}

function rowsIn(part: ItemsPart): ItemEntry[] {
  return part.kind === "group" || part.kind === "finished" ? part.rows : [];
}

function rowOf(shown: ListsSnapshot, id: string): ItemEntry | undefined {
  return shown.parts
    .flatMap(rowsIn)
    .find((row) => "item" in row && row.item.id === id);
}

function idsIn(shown: ListsSnapshot, key: string): string[] {
  const part = partOf(shown, key);
  return (part ? rowsIn(part) : []).map((row) =>
    "item" in row ? row.item.id : "",
  );
}

function same(before: ListsSnapshot, after: ListsSnapshot): string[] {
  return ITEMS.map(({ id }) => id).filter(
    (id) => rowOf(before, id) === rowOf(after, id),
  );
}

beforeEach(() => {
  SelectionStore.query.value = "";
  SelectionStore.place.value = "items";
  SelectionStore.finishedOpen.value = [];
  RowStore.editing.value = {};
});

test("a board that says the same gives the same groups and rows", () => {
  const before = lists(ITEMS);
  const after = lists(ITEMS, { shown: before });
  assert.strictEqual(after.parts, before.parts);
});

test("a changed item gives another row for itself alone, and another group around it", () => {
  const before = lists(ITEMS);
  const after = lists(withChanged("second", { title: "Second, reworded" }), {
    shown: before,
  });
  assert.deepStrictEqual(same(before, after), ["first", "report", "done"]);
  assert.notStrictEqual(partOf(after, "needs"), partOf(before, "needs"));
  for (const key of ["reports", "finished-items"]) {
    assert.ok(partOf(after, key), key);
    assert.strictEqual(partOf(after, key), partOf(before, key), key);
  }
});

test("a report written again gives another row, also with the same words", () => {
  const before = lists(ITEMS);
  for (const change of [{ seq: 2 }, { createdAt: "2026-01-02T10:00:00Z" }])
    assert.deepStrictEqual(
      same(before, lists(withChanged("report", change), { shown: before })),
      ["first", "second", "done"],
    );
});

test("one read report changed leaves the other rows and folds the same", () => {
  const read = (id: string, title: string): Item => ({
    id,
    kind: "report",
    status: "done",
    title,
    resolvedAt: "2026-01-01T10:00:00Z",
  });
  const items: Item[] = [
    read("kept", "Kept"),
    read("reworded", "Before"),
    { id: "done", kind: "action", status: "done", title: "Done" },
  ];
  const before = lists(items);
  const after = lists([items[0]!, read("reworded", "After"), items[2]!], {
    shown: before,
  });
  assert.strictEqual(rowOf(after, "kept"), rowOf(before, "kept"));
  assert.notStrictEqual(rowOf(after, "reworded"), rowOf(before, "reworded"));
  assert.ok(partOf(after, "finished-items"));
  assert.strictEqual(
    partOf(after, "finished-items"),
    partOf(before, "finished-items"),
  );
  assert.strictEqual(lists(items, { shown: before }).parts, before.parts);
});

/* The lists on screen with one item anew, as a change of it is drawn while the redraw waits. */
function anew(before: ListsSnapshot, items: Item[], id: string): ListsSnapshot {
  SelectionStore.items.value = structuredClone(items);
  return withItemAnew(before, session("s"), { sid: "s", id });
}

/* Each fold as its key, whether it is open, the ids in it, how many more it has and its number. */
function foldsIn(shown: ListsSnapshot) {
  return shown.parts.flatMap((part) =>
    part.kind === "finished"
      ? [[part.key, part.open, idsIn(shown, part.key), part.more, part.count]]
      : [],
  );
}

test("an item that is over lands in its fold, one not drawn before too, and the others stay", () => {
  const items: Item[] = [
    { id: "choice", kind: "action", status: "open", title: "Choose" },
    { id: "note", kind: "report", status: "open", title: "Note" },
    { id: "done", kind: "action", status: "done", title: "Done" },
  ];
  const read = items.map((item) =>
    item.id === "note" ? { ...item, status: "done" } : item,
  );
  for (const open of [false, true]) {
    SelectionStore.finishedOpen.value = open ? ["read-reports"] : [];
    const before = lists(items);
    assert.deepStrictEqual(foldsIn(before), [
      ["finished-items", false, ["done"], 0, 1],
    ]);
    const after = anew(before, read, "note");
    assert.deepStrictEqual(foldsIn(after), [
      ["read-reports", open, ["note"], 0, 1],
      ["finished-items", false, ["done"], 0, 1],
    ]);
    assert.strictEqual(
      partOf(after, "finished-items"),
      partOf(before, "finished-items"),
    );
    assert.strictEqual(partOf(after, "needs"), partOf(before, "needs"));
  }
});

test("a fold that is cut keeps its number of rows and counts the item that came anew", () => {
  const done = (day: number): Item => ({
    id: "done-" + day,
    kind: "action",
    status: "done",
    title: "Done " + day,
    resolvedAt: `2026-01-0${day}T10:00:00Z`,
  });
  const items: Item[] = [
    ...[1, 2, 3, 4, 5].map(done),
    { id: "late", kind: "action", status: "open", title: "Late" },
    { id: "read", kind: "report", status: "done", title: "Read" },
  ];
  const closed = items.map((item) =>
    item.id === "late"
      ? { ...item, status: "done", resolvedAt: "2026-01-09T10:00:00Z" }
      : item,
  );
  const before = lists(items);
  const after = anew(before, closed, "late");
  assert.deepStrictEqual(foldsIn(after)[1], [
    "finished-items",
    false,
    ["late", "done-5", "done-4", "done-3", "done-2"],
    1,
    6,
  ]);
  assert.strictEqual(
    partOf(after, "read-reports"),
    partOf(before, "read-reports"),
  );
});

test("an item that leaves its group leaves the other rows the same", () => {
  const before = lists(ITEMS);
  const after = lists(ITEMS.slice(1), { shown: before });
  assert.deepStrictEqual(idsIn(after, "needs"), ["second"]);
  assert.strictEqual(rowOf(after, "second"), rowOf(before, "second"));
});

test("a tick that the session takes back puts the item's row alone among what needs the user", () => {
  const ticked = withChanged("second", { user: { done: true } });
  const before = lists(ticked);
  assert.deepStrictEqual(idsIn(before, "needs"), ["first"]);
  const now = structuredClone(ITEMS);
  SelectionStore.items.value = now;
  const after = withTakenBack(
    before,
    session("s"),
    (id) => now.find((item) => item.id === id) ?? null,
  );
  assert.ok(after);
  assert.deepStrictEqual(idsIn(after, "needs"), ["first", "second"]);
  assert.deepStrictEqual(idsIn(after, "finished-items"), ["done"]);
  assert.deepStrictEqual(same(before, after), ["first", "report", "done"]);
});

test("hidden lists come back with their rows, as lists that come on screen", () => {
  const hidden = lists(ITEMS);
  const after = lists(ITEMS, { hidden });
  assert.notStrictEqual(after.shownAs, hidden.shownAs);
  assert.strictEqual(after.parts, hidden.parts);
});

test("a change of the initiative leaves everything of the items the same", () => {
  const before = listsOf(withInitiative(), ITEMS);
  const after = listsOf(
    withInitiative({ stamp: "2", counts: { completed: 2 } }),
    ITEMS,
    { shown: before },
  );
  assert.notStrictEqual(after.initiative, before.initiative);
  assert.strictEqual(after.parts, before.parts);
});

test("a change of an item leaves the initiative the same", () => {
  const before = listsOf(withInitiative(), ITEMS);
  const after = listsOf(
    withInitiative(),
    withChanged("second", { title: "Second, reworded" }),
    { shown: before },
  );
  assert.notStrictEqual(after.parts, before.parts);
  assert.ok(after.initiative);
  assert.strictEqual(after.initiative, before.initiative);
});

test("another place comes on screen anew, with the content of both the same", () => {
  const items = listsOf(withInitiative(), ITEMS);
  SelectionStore.place.value = "initiative";
  const initiative = listsOf(withInitiative(), ITEMS, { shown: items });
  assert.notStrictEqual(initiative.shownAs, items.shownAs);
  assert.strictEqual(initiative.parts, items.parts);
  assert.strictEqual(initiative.initiative, items.initiative);
});

test("the outline has the rows of the place on screen alone", () => {
  const keysAt = (place: "items" | "initiative") => {
    SelectionStore.place.value = place;
    const outline = outlineOf(listsOf(withInitiative(), ITEMS));
    return rowsOf(outline).map(({ key }) => key);
  };
  const items = keysAt("items");
  const initiative = keysAt("initiative");
  assert.ok(items.length > 0);
  assert.ok(initiative.length > 0);
  assert.deepStrictEqual(
    items.filter((key) => initiative.includes(key)),
    [],
  );
});

test("nothing is taken over from the lists of another session", () => {
  const before = lists(ITEMS);
  for (const other of [{ shown: before }, { hidden: before }]) {
    const after = lists(ITEMS, other, "t");
    assert.notStrictEqual(after.shownAs, before.shownAs);
    assert.deepStrictEqual(same(before, after), []);
  }
});
