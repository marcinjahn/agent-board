import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

const KEY = "agent-board.device";
const STORED = '{"token":"a-made-up-token","name":"Test browser"}';

beforeEach(() => {
  vi.resetModules();
});

afterEach(() => {
  vi.unstubAllGlobals();
});

/* The store as a page loads it whose browser holds `stored` under the store's key. */
async function loadedWith(stored: string | null) {
  const values = new Map(stored === null ? [] : [[KEY, stored]]);
  vi.stubGlobal("window", {
    localStorage: {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, value),
      removeItem: (key: string) => values.delete(key),
    },
  });
  return { values, Store: await import("../../src/stores/pairing.ts") };
}

test("a stored device is paired when the page opens", async () => {
  const { Store } = await loadedWith(STORED);

  assert.deepStrictEqual(Store.pairing.value, {
    state: "paired",
    token: "a-made-up-token",
    name: "Test browser",
  });
});

test.each([null, "", "{", "null", "7", '{"token":"t"}'])(
  "nothing usable stored is not paired: %s",
  async (stored) => {
    const { Store } = await loadedWith(stored);

    assert.deepStrictEqual(Store.pairing.value, { state: "notPaired" });
    assert.strictEqual(Store.deviceToken(), null);
  },
);

test("forgetting a dead token removes it from the browser", async () => {
  const { values, Store } = await loadedWith(STORED);

  Store.forgetDevice("a-made-up-token");

  assert.strictEqual(values.has(KEY), false);
  assert.deepStrictEqual(Store.pairing.value, { state: "noLongerPaired" });
});

test("a token that another tab has stored since stays", async () => {
  const { values, Store } = await loadedWith(STORED);
  values.set(KEY, '{"token":"newer-token","name":"Test browser 2"}');

  Store.forgetDevice("a-made-up-token");

  assert.strictEqual(Store.deviceToken(), "newer-token");
  assert.strictEqual(values.has(KEY), true);
});

test("a late refusal of a replaced token changes nothing", async () => {
  const { Store } = await loadedWith(STORED);
  Store.keepDevice({ token: "newer-token", name: "Test browser 2" });

  Store.forgetDevice("a-made-up-token");

  assert.strictEqual(Store.deviceToken(), "newer-token");
});
