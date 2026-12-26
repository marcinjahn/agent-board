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

  assert.doesNotThrow(() => Remembered.storeValue("agent-board.terminal", "closed"));
  assert.strictEqual(Remembered.storedValue("agent-board.terminal"), null);
  assert.deepStrictEqual(Remembered.rememberedViews(), {});
  assert.deepStrictEqual({ ...Remembered.readNotified() }, {});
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
