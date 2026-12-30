/* The kept board on the device: when it is written, when it is deleted, and what it holds. */

import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

const KEY = "agent-board.kept-board./board/";
const READ_AT = Date.parse("2026-01-01T12:00:00Z");

beforeEach(() => vi.resetModules());
afterEach(() => vi.unstubAllGlobals());

/* The store in a browser that remembers, until `device.refuses` is set. */
async function loaded(entries: Record<string, string> = {}) {
  const stored = new Map(Object.entries(entries));
  const device = { refuses: false };
  vi.stubGlobal("window", {
    localStorage: {
      getItem: (key: string) => stored.get(key) ?? null,
      setItem: (key: string, value: string) => {
        if (device.refuses) throw new Error("the quota is used up");
        stored.set(key, value);
      },
      removeItem: (key: string) => void stored.delete(key),
    },
  });
  vi.stubGlobal("location", { pathname: "/board/" });
  /* It leaves a value of its own in the storage. */
  vi.doMock("../../src/rules/storage-carry-over.ts", () => ({
    carryOver: () => {},
  }));
  const store = await import("../../src/stores/kept-board.ts");
  const keptText = () => {
    const kept = stored.get(KEY);
    return kept === undefined
      ? null
      : (JSON.parse(kept) as { text: string }).text;
  };
  return { store, stored, device, keptText };
}

const boardText = (title: string) =>
  JSON.stringify({ sessions: [{ id: "a", title, items: [] }] });

test("the kept board is the text of the read and its time, in one place that names the page's path", async () => {
  const { store, stored } = await loaded({ "agent-board.views": "{}" });
  const text = boardText("one");
  store.keepBoard(text, READ_AT);

  assert.deepStrictEqual([...stored.keys()], ["agent-board.views", KEY]);
  assert.deepStrictEqual(JSON.parse(stored.get(KEY)!), {
    readAt: READ_AT,
    text,
  });
  assert.deepStrictEqual(store.readKeptBoard(), {
    board: JSON.parse(text),
    readAt: READ_AT,
  });
});

test("the first read is written at once, a later one only 30 seconds after the last that was", async () => {
  const { store, keptText } = await loaded();
  store.keepBoard(boardText("one"), READ_AT);
  assert.strictEqual(keptText(), boardText("one"));
  store.keepBoard(boardText("two"), READ_AT + 29999);
  assert.strictEqual(keptText(), boardText("one"));
  store.keepBoard(boardText("three"), READ_AT + 30000);
  assert.strictEqual(keptText(), boardText("three"));
  store.keepBoard(boardText("four"), READ_AT + 59999);
  assert.strictEqual(keptText(), boardText("three"));
});

test("a board that did not change has its time brought forward", async () => {
  const { store } = await loaded();
  store.keepBoard(boardText("one"), READ_AT);
  store.keepBoard(boardText("one"), READ_AT + 30000);
  assert.strictEqual(store.readKeptBoard()?.readAt, READ_AT + 30000);
});

test("the newest read is written before its time when that is asked for, and once", async () => {
  const { store, stored, keptText } = await loaded();
  store.writeKeptBoard();
  assert.strictEqual(stored.size, 0);

  store.keepBoard(boardText("one"), READ_AT);
  store.keepBoard(boardText("two"), READ_AT + 2000);
  store.writeKeptBoard();
  assert.strictEqual(keptText(), boardText("two"));

  stored.clear();
  store.writeKeptBoard();
  assert.strictEqual(stored.size, 0);
});

test("a text that the device refuses takes the older copy away, and is tried again 30 seconds later", async () => {
  const { store, stored, device, keptText } = await loaded();
  store.keepBoard(boardText("one"), READ_AT);
  device.refuses = true;
  store.keepBoard(boardText("two"), READ_AT + 30000);
  assert.strictEqual(stored.has(KEY), false);

  device.refuses = false;
  store.keepBoard(boardText("three"), READ_AT + 32000);
  assert.strictEqual(stored.has(KEY), false);
  store.keepBoard(boardText("four"), READ_AT + 60000);
  assert.strictEqual(keptText(), boardText("four"));
});

const kept = (text: unknown, readAt: unknown = READ_AT) =>
  JSON.stringify({ readAt, text });

test.each([
  ["no JSON", "{"],
  ["null", "null"],
  ["without a time", JSON.stringify({ text: boardText("one") })],
  ["with a time that is none", kept(boardText("one"), 1e300)],
  ["with a board that is no text", kept({ sessions: [] })],
  ["with a text that is no JSON", kept('{"sessions": [')],
  ["with a text that is no board", kept('{"error": "out of order"}')],
  ["with a session without its items", kept('{"sessions": [{"id": "a"}]}')],
  ["with a session that is none", kept('{"sessions": [null]}')],
])("a stored value %s is deleted and counts as none", async (_what, value) => {
  const { store, stored } = await loaded({ [KEY]: value });
  assert.strictEqual(store.readKeptBoard(), null);
  assert.strictEqual(stored.has(KEY), false);
});

test("without a stored value there is no kept board", async () => {
  const { store } = await loaded();
  assert.strictEqual(store.readKeptBoard(), null);
});

test("deleting takes the kept board alone, with what waited to be written, and the next read is kept again", async () => {
  const { store, stored, keptText } = await loaded({
    "agent-board.views": "{}",
    "agent-board.kept-board./other/": "of another board",
  });
  store.keepBoard(boardText("one"), READ_AT);
  store.keepBoard(boardText("two"), READ_AT + 2000);
  store.deleteKeptBoard();
  store.writeKeptBoard();
  assert.deepStrictEqual(
    [...stored.keys()],
    ["agent-board.views", "agent-board.kept-board./other/"],
  );

  store.keepBoard(boardText("three"), READ_AT + 4000);
  assert.strictEqual(keptText(), boardText("three"));
});
