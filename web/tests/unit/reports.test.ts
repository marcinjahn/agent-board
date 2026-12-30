import assert from "node:assert";
import { beforeEach, test } from "vitest";

import { outlineOf, readLists } from "../../src/overview-lists.ts";
import type { ItemEntry, ListsSnapshot } from "../../src/overview-lists.ts";
import { toReadWords } from "../../src/marks.ts";
import type { DeployCall, Item, ViewName } from "../../src/payloads.ts";
import { answerDelivery, offersClose } from "../../src/rules/item-rules.ts";
import { rowsOf } from "../../src/rules/list-outline.ts";
import { answered, heldReport, turned } from "../../src/rules/read-reports.ts";
import { itemsShown, reportsToRead } from "../../src/sessions.ts";
import type { ListedSession } from "../../src/sessions.ts";
import * as BoardStore from "../../src/stores/board.ts";
import * as DeploysStore from "../../src/stores/deploys.ts";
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

function lists(
  items: Item[],
  query = "",
  declaredViews: ViewName[] = [],
  fields: Partial<ListedSession> = {},
): ListsSnapshot {
  const session = { ...SESSION, declaredViews, ...fields };
  BoardStore.sessions.value = [session];
  BoardStore.itemsBy.value = { s: items };
  SelectionStore.sid.value = "s";
  SelectionStore.items.value = itemsShown("s");
  SelectionStore.query.value = query;
  return readLists(session, null);
}

function idsOf(rows: ItemEntry[]): string[] {
  return rows.map((row) => ("item" in row ? row.item.id : ""));
}

function unreadIn(shown: ListsSnapshot): string[] {
  return shown.parts.flatMap((part) =>
    part.kind === "group" && part.key === "reports" ? idsOf(part.rows) : [],
  );
}

function readIn(shown: ListsSnapshot): string[] {
  return shown.parts.flatMap((part) =>
    part.kind === "finished" && part.key === "read-reports"
      ? idsOf(part.rows)
      : [],
  );
}

beforeEach(() => {
  DeploysStore.summary.value = null;
  SelectionStore.query.value = "";
  RowStore.editing.value = {};
});

/* ---------- the group ---------- */

test("unread reports stand by their order, then the longest waiting first", () => {
  const shown = lists([
    report("late", { createdAt: "2026-01-03T10:00:00Z" }),
    report("second", { order: 2, createdAt: "2026-01-01T10:00:00Z" }),
    report("early", { createdAt: "2026-01-02T10:00:00Z" }),
  ]);
  assert.deepStrictEqual(unreadIn(shown), ["early", "late", "second"]);
});

test("a report is unread until the user replies or closes it, and then among the read reports", () => {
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
  assert.deepStrictEqual(unreadIn(shown), ["open"]);
  assert.deepStrictEqual(readIn(shown).sort(), ["dropped", "read", "replied"]);
});

test("without an unread report there is no group for reports", () => {
  const { parts } = lists([report("read", { status: "done" })]);
  assert.deepStrictEqual(
    parts.map(({ key }) => key),
    ["read-reports"],
  );
});

test("with only unread reports nothing needs the user, and the page says what is left to do", () => {
  const { parts, empty } = lists([report("open")]);
  assert.deepStrictEqual(
    parts.map(({ key }) => key),
    ["reports"],
  );
  assert.strictEqual(
    empty,
    "Nothing needs you, but there is something to read below.",
  );
});

test("a deployment is no item of the session's page, open or over", () => {
  const deployment = (id: string, fields: Partial<Item>): Item => ({
    id,
    kind: "deploy",
    title: "Harbour lights",
    ...fields,
  });
  const { parts, empty } = lists([
    deployment("asks", { status: "open", deployState: "needs_you" }),
    deployment("over", { status: "done", deployState: "succeeded" }),
  ]);
  assert.deepStrictEqual(parts, []);
  assert.strictEqual(empty, "Nothing needs you right now.");
});

test("the row that opens the deploys heads the items of their hub alone, and no search", () => {
  const summary = {
    stamp: "1",
    waiting: 0,
    underWay: 1,
    offered: 0,
    calls: [],
  };
  const hub: ViewName[] = ["deployments"];
  DeploysStore.summary.value = summary;
  assert.strictEqual(lists([], "", hub).deploys, true);
  assert.strictEqual(lists([], "lights", hub).deploys, false);
  assert.strictEqual(lists([]).deploys, false);

  DeploysStore.summary.value = null;
  assert.strictEqual(lists([], "", hub).deploys, false, "an older server");
});

function callsForUser(...kinds: DeployCall["kind"][]): void {
  DeploysStore.summary.value = {
    stamp: "1",
    waiting: kinds.length,
    underWay: 0,
    offered: 0,
    calls: kinds.map((kind, at) => ({ key: String(at), kind })),
  };
}

test("the hub's page says that a deployment waits, and no other page does", () => {
  const hub: ViewName[] = ["deployments"];
  const nothing = "Nothing needs you right now.";
  const one = "Nothing here needs you. A deployment waits for you in Deploys.";
  callsForUser("held");
  assert.strictEqual(lists([], "", hub).empty, one);
  assert.strictEqual(lists([]).empty, nothing);
  assert.strictEqual(
    lists([report("open")], "", hub).empty,
    one + " There is something to read below.",
  );

  callsForUser("failed", "accept", "needs_hub");
  assert.strictEqual(
    lists([], "", hub).empty,
    "Nothing here needs you. 2 deployments wait for you in Deploys.",
  );

  callsForUser("accept");
  assert.strictEqual(lists([], "", hub).empty, nothing);
});

const STOPPED = {
  state: "your_turn",
  since: "2026-01-01T10:00:00Z",
  reason: "error",
  errorKind: "rate_limit",
};

const STOP = "Stopped on an error: the rate limit was reached.";
const RETRY = " A message in Control lets it try again.";

function emptyAfterStop(
  fields: Partial<ListedSession> = {},
  items: Item[] = [],
): string | null {
  return lists(items, "", [], {
    derivedState: STOPPED,
    controllable: true,
    ...fields,
  }).empty;
}

test("a session stopped on an error says so, and how to try again where Control is live", () => {
  assert.strictEqual(emptyAfterStop(), STOP + RETRY);
  assert.strictEqual(emptyAfterStop({ controllable: false }), STOP);
  const { errorKind, ...unnamed } = STOPPED;
  assert.strictEqual(
    emptyAfterStop({ derivedState: unnamed }),
    "Stopped on an error." + RETRY,
  );
});

test("a session stopped on an error still points to the reports below", () => {
  const below = " There is something to read below.";
  assert.strictEqual(
    emptyAfterStop({}, [report("open")]),
    STOP + RETRY + below,
  );
  assert.strictEqual(
    emptyAfterStop({ controllable: false }, [report("open")]),
    STOP + below,
  );
});

test("a hub stopped on an error says too that a deployment waits", () => {
  callsForUser("held");
  assert.strictEqual(
    emptyAfterStop({ declaredViews: ["deployments"] }),
    STOP + RETRY + " A deployment waits for you in Deploys.",
  );
});

test("an ended session says nothing of its stop, and an open item leaves no sentence", () => {
  assert.strictEqual(
    emptyAfterStop({ live: false }),
    "Nothing needs you right now.",
  );
  assert.strictEqual(
    emptyAfterStop({}, [
      { id: "choice", kind: "decision", status: "open", title: "Choose" },
    ]),
    null,
  );
});

test("the outline has the reports after the items that need the user and before the finished ones", () => {
  const keys = rowsOf(
    outlineOf(
      lists([
        report("read", { status: "done" }),
        report("unread"),
        { id: "choice", kind: "decision", status: "open", title: "Choose" },
      ]),
    ),
  ).map(({ key }) => key);
  assert.deepStrictEqual(keys, ["s/choice", "s/unread", "s/read"]);
});

/* ---------- the search ---------- */

test("a search finds an unread report by title and body, a read one by title only", () => {
  const items = [
    report("a", { title: "Alpha", body: "has walnut inside" }),
    report("b", { title: "Beta", status: "done", body: "has walnut too" }),
  ];
  assert.deepStrictEqual(unreadIn(lists(items, "walnut")), ["a"]);
  assert.deepStrictEqual(readIn(lists(items, "walnut")), []);
  assert.deepStrictEqual(readIn(lists(items, "beta")), ["b"]);
});

test("a search that finds nothing says, where there are read reports, that their texts are not searched", () => {
  const read = report("b", { status: "done", body: "has walnut inside" });
  assert.strictEqual(
    lists([read], "walnut").empty,
    "No items match “walnut”. The texts of read reports are not searched.",
  );
});

test("a search that finds only a report does not say that nothing matches", () => {
  assert.strictEqual(
    lists([report("a", { title: "Alpha" })], "alpha").empty,
    null,
  );
  assert.strictEqual(
    lists([report("a", { title: "Alpha" })], "gamma").empty,
    "No items match “gamma”.",
  );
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
