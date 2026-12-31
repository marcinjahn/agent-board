import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  vi.doUnmock("../../src/page.tsx");
  vi.doUnmock("../../src/page-history.ts");
});

/* The open pairing screen, with a server that answers every request with `reply`. */
async function opened(code: string, reply: () => Promise<Response>) {
  const sent: unknown[] = [];
  const stored = new Map<string, string>();
  vi.stubGlobal("window", {
    localStorage: {
      getItem: (key: string) => stored.get(key) ?? null,
      setItem: (key: string, value: string) => void stored.set(key, value),
      removeItem: (key: string) => void stored.delete(key),
    },
  });
  vi.stubGlobal("navigator", { userAgent: "", maxTouchPoints: 0 });
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  vi.stubGlobal("fetch", (_path: string, options: RequestInit) => {
    sent.push(JSON.parse(String(options.body)));
    return reply();
  });
  vi.doMock("../../src/page.tsx", () => ({ makeRoomForSheet: () => {} }));
  vi.doMock("../../src/page-history.ts", () => ({ tellHistory: () => {} }));
  const screen = await import("../../src/pairing-screen.ts");
  const store = await import("../../src/stores/pairing.ts");
  screen.openPairing(code);
  return { screen, store, sent };
}

const answered = (body: unknown, status = 200) =>
  Promise.resolve(new Response(JSON.stringify(body), { status }));

test("a whole link pairs with the code in it, under the name on the screen", async () => {
  const page = await opened("", () =>
    answered({ token: "made-up-token", name: "Tablet" }),
  );
  page.screen.typePairing({
    code: "https://desk.example.test/#pair=MADE-UP1",
    name: " Tablet ",
  });
  await page.screen.pairBrowser();

  assert.deepStrictEqual(page.sent, [{ code: "MADE-UP1", name: "Tablet" }]);
  assert.strictEqual(page.store.pairingScreen.value?.done, true);
  assert.strictEqual(page.store.pairing.value.state, "paired");
});

test("a refusal is told in the server's words, and the screen stays", async () => {
  const page = await opened("MADE-UP1", () =>
    answered({ error: "made-up refusal" }, 403),
  );
  await page.screen.pairBrowser();

  assert.strictEqual(
    page.store.pairingScreen.value?.refusal,
    "made-up refusal",
  );
  assert.strictEqual(page.store.pairingScreen.value?.done, false);
  assert.strictEqual(page.store.pairing.value.state, "notPaired");
});

test("nothing is asked without a code", async () => {
  const page = await opened("", () => answered({}));
  await page.screen.pairBrowser();

  assert.deepStrictEqual(page.sent, []);
  assert.ok(page.store.pairingScreen.value?.refusal);
});

test("an answer for a screen that was closed changes no later one", async () => {
  let answer = (_response: Response) => {};
  const page = await opened(
    "MADE-UP1",
    () => new Promise((resolve) => (answer = resolve)),
  );
  const pairing = page.screen.pairBrowser();
  page.screen.closePairing();
  page.screen.openPairing();
  answer(new Response('{"error": "made-up refusal"}', { status: 403 }));
  await pairing;

  assert.strictEqual(page.store.pairingScreen.value?.refusal, null);
});
