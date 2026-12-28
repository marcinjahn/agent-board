import assert from "node:assert";
import { beforeEach, test } from "vitest";

import { outlineOf, readLists } from "../../src/overview-lists.ts";
import type { ListsSnapshot } from "../../src/overview-lists.ts";
import { toReadWords } from "../../src/marks.ts";
import type { Item } from "../../src/payloads.ts";
import { answerDelivery, offersClose } from "../../src/rules/item-rules.ts";
import { rowsOf } from "../../src/rules/list-outline.ts";
import { answered, heldReport, turned } from "../../src/rules/read-reports.ts";
import { reportsToRead } from "../../src/sessions.ts";
import type { ListedSession } from "../../src/sessions.ts";
import * as BoardStore from "../../src/stores/board.ts";
import * as RowStore from "../../src/stores/rows.ts";
import * as SelectionStore from "../../src/stores/selection.ts";

const SESSION = {
  id: "s",
  needsYou: 0,
  live: true,
  controllable: false,
  items: [],
} satisfies ListedSession;

function report(id: string, fields: Partial<Item> = {}): Item {
  return {
    id,
    kind: "report",
    status: "open",
    title: "Report " + id,
    body: "Body of " + id,
    createdAt: "2026-01-01T10:00:00Z",
    seq: 1,
    ...fields,
  };
}

function lists(items: Item[], query = ""): ListsSnapshot {
  BoardStore.sessions.value = [SESSION];
  BoardStore.itemsBy.value = { s: items };
  SelectionStore.sid.value = "s";
  SelectionStore.items.value = items;
  SelectionStore.query.value = query;
  return readLists(SESSION, null);
}

function unreadIn(shown: ListsSnapshot): string[] {
  return (shown.reports?.group.rows ?? []).map((row) =>
    "item" in row ? row.item.id : "",
  );
}

function doneIn(shown: ListsSnapshot): string[] {
  return shown.finished
    .filter(({ key }) => key === "done")
    .flatMap(({ rows }) =>
      rows.map((row) => ("item" in row ? row.item.id : "")),
    );
}

beforeEach(() => {
  SelectionStore.query.value = "";
  RowStore.editing.value = {};
  RowStore.reportsFolded.value = false;
});

/* ---------- the section ---------- */

test("unread reports stand by their order, then the longest waiting first", () => {
  const shown = lists([
    report("late", { createdAt: "2026-01-03T10:00:00Z" }),
    report("second", { order: 2, createdAt: "2026-01-01T10:00:00Z" }),
    report("early", { createdAt: "2026-01-02T10:00:00Z" }),
  ]);
  assert.deepStrictEqual(unreadIn(shown), ["early", "late", "second"]);
  assert.strictEqual(shown.reports?.head.count, 3);
});

test("a report is unread until it is closed, and then among the finished items", () => {
  const shown = lists([
    report("open"),
    report("replied", {
      pending: true,
      user: { answer: "Thanks" },
      typed: "sending",
    }),
    report("read", { status: "done" }),
    report("dropped", { status: "dropped" }),
  ]);
  assert.deepStrictEqual(unreadIn(shown), ["open", "replied"]);
  assert.deepStrictEqual(doneIn(shown).sort(), ["dropped", "read"]);
});

test("without an unread report there is no section for reports", () => {
  assert.strictEqual(lists([report("read", { status: "done" })]).reports, null);
});

test("unread reports are not in the number of the items that need the user", () => {
  const shown = lists([report("open")]);
  assert.strictEqual(shown.items.head.count, 0);
  assert.deepStrictEqual(shown.items.groups, []);
});

test("the outline has the reports after the items that wait and before the finished ones", () => {
  const keys = rowsOf(
    outlineOf(
      lists([
        report("read", { status: "done" }),
        report("unread"),
        { id: "choice", kind: "decision", status: "open", title: "Choose" },
      ]),
    ),
  ).map(({ key }) => key);
  assert.deepStrictEqual(keys, [
    "s/choice",
    "reports/head",
    "s/unread",
    "s/read",
  ]);
});

/* ---------- the search ---------- */

test("a search finds an unread report by title and body, a read one by title only", () => {
  const items = [
    report("a", { title: "Alpha", body: "has walnut inside" }),
    report("b", { title: "Beta", status: "done", body: "has walnut too" }),
  ];
  assert.deepStrictEqual(unreadIn(lists(items, "walnut")), ["a"]);
  assert.deepStrictEqual(doneIn(lists(items, "walnut")), []);
  assert.deepStrictEqual(doneIn(lists(items, "beta")), ["b"]);
});

test("a search that finds only a report does not say that nothing matches", () => {
  assert.strictEqual(
    lists([report("a", { title: "Alpha" })], "alpha").items.empty,
    null,
  );
  assert.ok(lists([report("a", { title: "Alpha" })], "gamma").items.empty);
});

/* ---------- the number ---------- */

test("the number to read counts unread reports without a reply", () => {
  lists([
    report("a"),
    report("b", { user: { answer: "Thanks" }, pending: true }),
    report("c", { status: "done" }),
    { id: "d", kind: "decision", status: "open", title: "Choose" },
  ]);
  assert.strictEqual(toReadWords(reportsToRead(SESSION).length), "1 to read");
});

test("with nothing to read there is no number", () => {
  assert.strictEqual(toReadWords(0), "");
});

/* ---------- what a report offers ---------- */

test("a report without a reply says nothing of a delivery", () => {
  assert.strictEqual(answerDelivery(report("a"), SESSION), null);
  assert.strictEqual(offersClose(report("a"), null), false);
});

test("a reply that did not arrive can be sent again, and its report closed", () => {
  for (const typed of ["failed", "unconfirmed"] as const) {
    const item = report("a", {
      user: { answer: "Thanks" },
      pending: true,
      typed,
    });
    const delivery = answerDelivery(item, SESSION);
    assert.strictEqual(delivery?.sendAgain, true, typed);
    assert.strictEqual(offersClose(item, delivery), true, typed);
  }
});

test("a reply on its way offers neither", () => {
  const item = report("a", {
    user: { answer: "Thanks" },
    pending: true,
    typed: "sending",
  });
  const delivery = answerDelivery(item, SESSION);
  assert.strictEqual(delivery?.sendAgain, false);
  assert.strictEqual(offersClose(item, delivery), false);
});

test("a closed report offers nothing", () => {
  const item = report("a", {
    status: "done",
    user: { answer: "Thanks" },
    typed: "delivered",
  });
  const delivery = answerDelivery(item, SESSION);
  assert.strictEqual(delivery?.sendAgain, false);
  assert.strictEqual(offersClose(item, delivery), false);
});

/* ---------- the body of a read report ---------- */

test("opening a read report asks for its body once and keeps it while it is closed again", () => {
  const item = report("a", { status: "done", seq: 4 });
  const opened = turned(item, undefined, true);
  assert.deepStrictEqual([opened.open, opened.asked], [true, true]);
  const loaded = answered(opened, opened.version, "The text");
  const reopened = turned(item, turned(item, loaded, false), true);
  assert.deepStrictEqual([reopened.body, reopened.asked], ["The text", false]);
});

test("a body that failed to load is asked for again", () => {
  const item = report("a", { status: "done" });
  const opened = turned(item, undefined, true);
  const failed = answered(opened, opened.version, null);
  assert.strictEqual(failed?.asked, false);
  assert.strictEqual(turned(item, failed, true).asked, true);
});

test("a report written again is closed, and its body fetched anew", () => {
  const first = report("a", { status: "done", seq: 4 });
  const again = report("a", { status: "done", seq: 9 });
  const opened = turned(first, undefined, true);
  const loaded = answered(opened, opened.version, "The first text");
  assert.strictEqual(heldReport(again, loaded), null);
  const reopened = turned(again, loaded, true);
  assert.deepStrictEqual([reopened.body, reopened.asked], [null, true]);
  assert.deepStrictEqual(
    answered(reopened, opened.version, "The first text"),
    reopened,
  );
});
