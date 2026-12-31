import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { DeployCall, Item } from "../../src/payloads.ts";
import { itemKey } from "../../src/rules/session-follow.ts";

const NOTIFIED = "agent-board.notified";
const SETTLED_MS = 3_000;

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.doUnmock("../../src/page.tsx");
  vi.doUnmock("../../src/open-session.ts");
  vi.doUnmock("../../src/opened-row.ts");
});

type Raised = { title: string; onclick?: () => void; close: () => void };

/* The module in a hidden page whose user switched the notifications of open items on. `refusing`
   is a browser that raises none for a page. */
async function loaded({ refusing = false } = {}) {
  const raised: Raised[] = [];
  const log: string[] = [];
  const values = new Map([["agent-board.browser-notifications", "on"]]);
  class Notification {
    static permission = "granted";
    onclick?: () => void;
    constructor(readonly title: string) {
      if (refusing) throw new TypeError("Illegal constructor");
      raised.push(this);
    }
    close() {
      log.push("closed");
    }
  }
  vi.stubGlobal("Notification", Notification);
  vi.stubGlobal("document", { hidden: true });
  vi.stubGlobal("navigator", {});
  const listeners = new Map<string, () => void>();
  vi.stubGlobal("window", {
    addEventListener: (type: string, listener: () => void) =>
      listeners.set(type, listener),
    isSecureContext: true,
    Notification,
    focus: () => log.push("window"),
    localStorage: {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, value),
      removeItem: (key: string) => values.delete(key),
    },
  });
  vi.doMock("../../src/page.tsx", () => ({
    setNote: (text: string) => log.push(text),
    drawRowValues: () => {},
    closeSheets: () => log.push("sheets closed"),
  }));

  vi.doMock("../../src/open-session.ts", () => ({
    openSession: (sid: string, place?: string) => {
      log.push(`open ${sid} ${place}`);
      landings.push(TapStore.landing.value);
    },
    openNoticedDeploy: (entry: string | null) => log.push(`deploys ${entry}`),
  }));
  vi.doMock("../../src/opened-row.ts", () => ({
    openRow: ({ key }: { key: string }, { by }: { by: string }) =>
      log.push(`row ${key} by ${by}`),
  }));
  const TapStore = await import("../../src/stores/tap.ts");
  const landings: unknown[] = [];
  const Notices = await import("../../src/notices.ts");
  const BoardStore = await import("../../src/stores/board.ts");
  const DeploysStore = await import("../../src/stores/deploys.ts");
  const { lastNotices } = await import("../../src/stores/notifications.ts");

  /* Takes in a board whose session `a` has these items. */
  function readItems(items: Item[]) {
    BoardStore.sessions.value = [
      { id: "a", needsYou: 0, live: true, controllable: true, items },
    ];
    BoardStore.itemsBy.value = { a: items };
    Notices.notifyOfBoard(Date.now());
  }
  /* Takes in a board whose session `a` has these open decisions. */
  function read(...titles: string[]) {
    readItems(
      titles.map((title) => ({
        id: title,
        kind: "decision",
        status: "open",
        title,
      })),
    );
  }
  /* Takes in a board without items on which the owner is called for these deploys. */
  function readCalls(...calls: DeployCall[]) {
    DeploysStore.summary.value = {
      stamp: "1",
      waiting: calls.length,
      underWay: 0,
      offered: 0,
      calls,
    };
    readItems([]);
  }
  return {
    raised,
    log,
    values,
    read,
    readItems,
    readCalls,
    Notices,
    BoardStore,
    TapStore,
    lastNotices,
    landings,
    listeners,
  };
}

test("a new item is notified of after the settle time, and a click goes to it", async () => {
  const { raised, log, landings, read } = await loaded();
  read();
  read("Which one?");
  await vi.advanceTimersByTimeAsync(SETTLED_MS - 1);
  assert.strictEqual(raised.length, 0);
  await vi.advanceTimersByTimeAsync(1);
  assert.strictEqual(raised.length, 1);

  raised[0]?.onclick?.();
  assert.deepStrictEqual(log, [
    "window",
    "sheets closed",
    "open a items",
    `row ${itemKey("a", "Which one?")} by notice`,
    "closed",
  ]);
  assert.deepStrictEqual(landings, [
    { sid: "a", key: itemKey("a", "Which one?") },
  ]);
});

const HELD: DeployCall = {
  key: "held:deploy-example-org-shop-42:5",
  kind: "held",
  id: "deploy-example-org-shop-42",
  repo: "shop",
  number: 42,
};

test("a deploy that waits is notified of once, and a click goes to its entry", async () => {
  const { raised, log, readCalls } = await loaded();
  readCalls();
  readCalls(HELD);
  await vi.advanceTimersByTimeAsync(SETTLED_MS);
  assert.deepStrictEqual(
    raised.map(({ title }) => title),
    ["Deploy waits for your signal"],
  );
  readCalls(HELD);
  await vi.advanceTimersByTimeAsync(SETTLED_MS);
  assert.strictEqual(raised.length, 1);

  raised[0]?.onclick?.();
  assert.deepStrictEqual(log, [
    "window",
    "sheets closed",
    "deploys deploy-example-org-shop-42",
    "closed",
  ]);
});

test("a click on the notice of a hub to accept goes to the place of the deploys", async () => {
  const { raised, log, readCalls } = await loaded();
  readCalls();
  readCalls({ key: "accept:other", kind: "accept" });
  await vi.advanceTimersByTimeAsync(SETTLED_MS);
  raised[0]?.onclick?.();
  assert.deepStrictEqual(log, [
    "window",
    "sheets closed",
    "deploys null",
    "closed",
  ]);
});

test("a deploy that waited before the page was opened is not notified of", async () => {
  const { raised, readCalls } = await loaded();
  readCalls(HELD);
  readCalls(HELD);
  await vi.advanceTimersByTimeAsync(SETTLED_MS);
  assert.strictEqual(raised.length, 0);
});

test("nothing is raised for an item that was closed or shown elsewhere before it settled", async () => {
  const { raised, values, read, lastNotices } = await loaded();
  read();
  read("Closed again");
  read();
  await vi.advanceTimersByTimeAsync(SETTLED_MS);
  assert.strictEqual(raised.length, 0);

  read("Seen in another tab");
  const keys = (lastNotices.value ?? []).flatMap(({ entries }) =>
    entries.map(({ key }) => key),
  );
  assert.strictEqual(keys.length, 1);
  values.set(
    NOTIFIED,
    JSON.stringify(Object.fromEntries(keys.map((key) => [key, Date.now()]))),
  );
  await vi.advanceTimersByTimeAsync(SETTLED_MS);
  assert.strictEqual(raised.length, 0);
});

test("a browser that refuses the notification breaks nothing", async () => {
  const { read } = await loaded({ refusing: true });
  read();
  read("Which one?");
  await vi.advanceTimersByTimeAsync(SETTLED_MS);
});

test("a session that has left the board is said to be gone, with the sheets closed", async () => {
  const { log, read, Notices, BoardStore } = await loaded();
  read();
  BoardStore.moved.value = { old: "a" };
  Notices.openNotified({ sid: "old", view: "control", item: null });
  Notices.openNotified({ sid: "gone", view: "control", item: null });
  assert.deepStrictEqual(log, [
    "sheets closed",
    "open a control",
    "sheets closed",
    Notices.SESSION_GONE,
  ]);
});

test("a tap is used once: nothing of it is left for a later redraw or a second landing", async () => {
  const { log, read, Notices, TapStore } = await loaded();
  read("one");
  const notice = { sid: "a", view: null, item: "one" };
  Notices.expectTap(notice);
  Notices.landTap(notice);
  assert.strictEqual(TapStore.landing.value, null);
  Notices.landTap(notice);
  assert.deepStrictEqual(log, [
    "sheets closed",
    "open a items",
    `row ${itemKey("a", "one")} by notice`,
  ]);
});

test("the row a tap leads to is marked for a moment, and its mark fades out", async () => {
  const { read, Notices, TapStore } = await loaded();
  read("one");
  Notices.openNotified({ sid: "a", view: null, item: "one" });
  assert.deepStrictEqual(TapStore.pointedAt.value, {
    key: itemKey("a", "one"),
  });
  await vi.advanceTimersByTimeAsync(2000);
  assert.deepStrictEqual(TapStore.pointedAt.value, {
    key: itemKey("a", "one"),
    fading: true,
  });
  await vi.advanceTimersByTimeAsync(10_000);
  assert.strictEqual(TapStore.pointedAt.value, null);
});

test("a reader who scrolled before the items came is not taken away", async () => {
  const { landings, listeners, read, Notices } = await loaded();
  read("one");
  Notices.followReader();
  const notice = { sid: "a", view: null, item: "one" };
  Notices.expectTap(notice);
  listeners.get("wheel")?.();
  Notices.landTap(notice);
  assert.deepStrictEqual(landings, [null]);
});

test("a session gone from the board is not spoken of where the address named it", async () => {
  const { log, read, Notices } = await loaded();
  read();
  const notice = { sid: "gone", view: null, item: "one" };
  Notices.expectTap(notice, true);
  Notices.landTap(notice);
  assert.deepStrictEqual(log, []);
});

function report(status: "open" | "done"): Item {
  return {
    id: "news",
    kind: "report",
    status,
    title: "News",
    body: "All is well.",
  };
}

test("a tap on an unread report goes to its row and marks it", async () => {
  const { landings, readItems, Notices, TapStore } = await loaded();
  readItems([report("open")]);
  Notices.openNotified({ sid: "a", view: null, item: "news" });
  assert.deepStrictEqual(landings, [{ sid: "a", key: itemKey("a", "news") }]);
  assert.deepStrictEqual(TapStore.pointedAt.value, {
    key: itemKey("a", "news"),
  });
});

test("a tap on a report that was read meanwhile lands at its session, and opens no row", async () => {
  const { log, landings, readItems, Notices, TapStore } = await loaded();
  readItems([report("done")]);
  Notices.openNotified({ sid: "a", view: null, item: "news" });
  assert.deepStrictEqual(log, ["sheets closed", "open a items"]);
  assert.deepStrictEqual(landings, [{ sid: "a", key: null }]);
  assert.strictEqual(TapStore.pointedAt.value, null);
});
