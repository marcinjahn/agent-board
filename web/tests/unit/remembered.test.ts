import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

beforeEach(() => {
  vi.resetModules();
});

afterEach(() => {
  vi.unstubAllGlobals();
});

/* The module as a page loads it whose browser holds `entries`. */
async function loadedWith(entries: Record<string, string>) {
  const values = new Map(Object.entries(entries));
  vi.stubGlobal("window", {
    localStorage: {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, value),
      removeItem: (key: string) => values.delete(key),
    },
  });
  return { values, Remembered: await import("../../src/stores/remembered.ts") };
}

test("a storage the browser refuses reads as nothing stored", async () => {
  vi.stubGlobal("window", {
    get localStorage() {
      throw new Error("refused");
    },
  });
  const Remembered = await import("../../src/stores/remembered.ts");

  assert.doesNotThrow(() =>
    Remembered.storeValue("agent-board.terminal", "closed"),
  );
  assert.strictEqual(Remembered.storedValue("agent-board.terminal"), null);
  assert.deepStrictEqual(Remembered.rememberedViews(), {});
  assert.deepStrictEqual({ ...Remembered.readNotified() }, {});
});

test("a window's value is read back until it is removed, and is no value of the browser", async () => {
  const { values, Remembered } = await loadedWith({});
  const ofWindow = new Map<string, string>();
  vi.stubGlobal("window", {
    ...window,
    sessionStorage: {
      getItem: (key: string) => ofWindow.get(key) ?? null,
      setItem: (key: string, value: string) => ofWindow.set(key, value),
      removeItem: (key: string) => ofWindow.delete(key),
    },
  });
  const key = Remembered.RELOADED_FOR_KEY;

  assert.strictEqual(Remembered.windowValue(key), null);
  Remembered.storeWindowValue(key, "a page build");
  assert.strictEqual(Remembered.windowValue(key), "a page build");
  assert.strictEqual(values.has(key), false);
  Remembered.storeWindowValue(key, null);
  assert.strictEqual(Remembered.windowValue(key), null);
});

test("a window whose storage the browser refuses remembers nothing", async () => {
  const { Remembered } = await loadedWith({});
  vi.stubGlobal("window", {
    get sessionStorage() {
      throw new Error("refused");
    },
  });
  const key = Remembered.RELOADED_FOR_KEY;

  assert.doesNotThrow(() => Remembered.storeWindowValue(key, "a page build"));
  assert.strictEqual(Remembered.windowValue(key), null);
});

test("values stored under the page's earlier name are there once the module is loaded", async () => {
  const { values, Remembered } = await loadedWith({
    "session-board.terminal": "closed",
  });

  assert.strictEqual(Remembered.storedValue("agent-board.terminal"), "closed");
  assert.strictEqual(values.get("agent-board.carried-over"), "yes");
});

test("remembered views and shown notices are read back as they were stored", async () => {
  const { values, Remembered } = await loadedWith({});

  Remembered.storeViews({ s1: "control" });
  Remembered.writeNotified({ "s1/i1": 5 });

  assert.strictEqual(values.get("agent-board.views"), '{"s1":"control"}');
  assert.strictEqual(values.get("agent-board.notified"), '{"s1/i1":5}');
  assert.deepStrictEqual(Remembered.rememberedViews(), { s1: "control" });
  assert.deepStrictEqual({ ...Remembered.readNotified() }, { "s1/i1": 5 });
});

test.each(["", "{", "null", "[1]", '"text"', "7"])(
  "a malformed record of views or notices reads as empty: %s",
  async (text) => {
    const { Remembered } = await loadedWith({
      "agent-board.views": text,
      "agent-board.notified": text,
    });

    assert.deepStrictEqual(Remembered.rememberedViews(), {});
    assert.deepStrictEqual({ ...Remembered.readNotified() }, {});
  },
);
