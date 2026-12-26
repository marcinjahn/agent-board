import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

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
  vi.stubGlobal("window", {
    isSecureContext: true,
    Notification,
    focus: () => log.push("window"),
    localStorage: {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, value),
      removeItem: (key: string) => values.delete(key),
    },
  });
  vi.doMock("../../src/page.tsx", () => ({ setNote: (text: string) => log.push(text) }));

  const { registerPageScript } = await import("../../src/page-script.ts");
  registerPageScript({
    openSession: (sid: string, view?: string) => log.push(`open ${sid} ${view}`),
  } as unknown as Parameters<typeof registerPageScript>[0]);
  const Notices = await import("../../src/notices.ts");
  const BoardStore = await import("../../src/stores/board.ts");
  const { lastNotices } = await import("../../src/stores/notifications.ts");

  /* Takes in a board whose session `a` has these open decisions. */
  function read(...titles: string[]) {
    const items = titles.map((title) => ({ id: title, kind: "decision", status: "open", title }));
    BoardStore.sessions.value = [{ id: "a", needsYou: 0, live: true, controllable: true, items }];
    BoardStore.itemsBy.value = { a: items };
    Notices.notifyOfBoard(Date.now());
  }
  return { raised, log, values, read, Notices, BoardStore, lastNotices };
}

test("a new item is notified of after the settle time, and a click opens its session", async () => {
  const { raised, log, read } = await loaded();
  read();
  read("Which one?");
  await vi.advanceTimersByTimeAsync(SETTLED_MS - 1);
  assert.strictEqual(raised.length, 0);
  await vi.advanceTimersByTimeAsync(1);
  assert.strictEqual(raised.length, 1);

  raised[0]?.onclick?.();
  assert.deepStrictEqual(log, ["window", "open a undefined", "closed"]);
});

test("nothing is raised for an item that was closed or shown elsewhere before it settled", async () => {
  const { raised, values, read, lastNotices } = await loaded();
  read();
  read("Closed again");
  read();
  await vi.advanceTimersByTimeAsync(SETTLED_MS);
  assert.strictEqual(raised.length, 0);

  read("Seen in another tab");
  const keys = (lastNotices.value ?? []).flatMap(({ entries }) => entries.map(({ key }) => key));
  assert.strictEqual(keys.length, 1);
  values.set(NOTIFIED, JSON.stringify(Object.fromEntries(keys.map((key) => [key, Date.now()]))));
  await vi.advanceTimersByTimeAsync(SETTLED_MS);
  assert.strictEqual(raised.length, 0);
});

test("a browser that refuses the notification breaks nothing", async () => {
  const { read } = await loaded({ refusing: true });
  read();
  read("Which one?");
  await vi.advanceTimersByTimeAsync(SETTLED_MS);
});

test("a session that has left the board is said to be gone", async () => {
  const { log, read, Notices, BoardStore } = await loaded();
  read();
  BoardStore.moved.value = { old: "a" };
  Notices.openNotified({ sid: "old", view: "control" });
  Notices.openNotified({ sid: "gone", view: "control" });
  assert.deepStrictEqual(log, ["open a control", Notices.SESSION_GONE]);
});
