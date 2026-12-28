import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

const PUBLIC_KEY = "BAECAwQF";
const DEVICE = "agent-board.push-device";
const NEEDS_YOU = "agent-board.browser-notifications";
const NOTIFIED = "agent-board.notified";
const ENDPOINT = "https://push.example.org/made-up-device";

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

type Answer = { status: number; body: unknown };

/* The module in a browser that allows notifications and holds `stored`. `answer` is the host's to
   each request below `api/push`, which it takes once `hostReady` is; `subscribe` is the push
   service's. */
async function loadedWith({
  stored = {},
  answer = () => ({ status: 200, body: { id: "made-up-id" } }),
  checked = { held: false },
  hostReady,
  subscribe,
}: {
  stored?: Record<string, string>;
  answer?: (path: string) => Answer;
  /* What the host answers to a check. */
  checked?: object;
  hostReady?: Promise<void>;
  subscribe?: () => Promise<never>;
}) {
  const values = new Map(Object.entries(stored));
  const posted: string[] = [];
  let asked = 0;
  let held: object | null = null;
  const subscription = {
    endpoint: ENDPOINT,
    options: {
      applicationServerKey: new Uint8Array([4, 1, 2, 3, 4, 5]).buffer,
    },
    toJSON: () => ({ endpoint: ENDPOINT, keys: { p256dh: "p", auth: "a" } }),
    unsubscribe: async () => {
      held = null;
      return true;
    },
  };
  const registration = {
    pushManager: {
      getSubscription: async () => held,
      subscribe: subscribe ?? (async () => (held = subscription)),
    },
  };
  const Notification = { permission: "granted" };
  vi.stubGlobal("Notification", Notification);
  vi.stubGlobal("window", {
    isSecureContext: true,
    Notification,
    PushManager: {},
    localStorage: {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, value),
      removeItem: (key: string) => values.delete(key),
    },
  });
  vi.stubGlobal("navigator", {
    serviceWorker: {
      ready: Promise.resolve(registration),
      register: async () => registration,
      getRegistration: async () => registration,
    },
  });
  vi.stubGlobal("fetch", async (address: string) => {
    const path = address.replace("api/push", "");
    if (path === "") {
      asked++;
      await hostReady;
      return Response.json({
        on: true,
        publicKey: PUBLIC_KEY,
        maySubscribe: true,
      });
    }
    posted.push(path);
    const { status, body } = path.endsWith("/check")
      ? { status: 200, body: checked }
      : answer(path);
    return Response.json(body, { status });
  });
  return {
    values,
    posted,
    asked: () => asked,
    holds: () => held !== null,
    Push: await import("../../src/push.ts"),
    Store: await import("../../src/stores/notifications.ts"),
  };
}

test("a host that refuses the subscription ends it, and its reason is kept", async () => {
  const { values, holds, Push, Store } = await loadedWith({
    answer: () => ({ status: 403, body: { error: "not from here" } }),
  });

  Push.switchNotifications("needsYou", true);
  assert.strictEqual(Store.notifyAsking.value, true);
  await vi.waitFor(() => assert.strictEqual(Store.notifyAsking.value, false));

  assert.deepStrictEqual(Store.pushFailure.value, {
    reason: "not from here",
    cause: "press",
  });
  assert.strictEqual(holds(), false);
  assert.strictEqual(values.get(DEVICE), undefined);
  assert.deepStrictEqual(Store.switchFacts.value?.on, {
    needsYou: true,
    turnEnded: false,
    reports: true,
  });
});

test("a push service that never answers frees the switches after its time", async () => {
  const { Push, Store } = await loadedWith({
    subscribe: () => new Promise(() => {}),
  });

  Push.switchNotifications("needsYou", true);
  await vi.advanceTimersByTimeAsync(29_000);
  assert.strictEqual(Store.notifyAsking.value, true);
  await vi.advanceTimersByTimeAsync(2_000);

  assert.strictEqual(Store.notifyAsking.value, false);
  assert.deepStrictEqual(Store.pushFailure.value, {
    reason: "",
    cause: "press",
  });
});

test("a refusal as the page opens is kept as one that no press caused", async () => {
  const { Push, Store } = await loadedWith({
    stored: { [DEVICE]: "made-up-id", [NEEDS_YOU]: "on" },
    answer: () => ({ status: 403, body: { error: "not from here" } }),
  });

  Push.openPush();
  await vi.waitFor(() => assert.strictEqual(Store.pushOpening.value, null));

  assert.deepStrictEqual(Store.pushFailure.value, {
    reason: "not from here",
    cause: "opening",
  });
});

test("a tap waits for the opening under way and asks the host nothing twice", async () => {
  const host = Promise.withResolvers<void>();
  const { posted, asked, Push, Store } = await loadedWith({
    stored: { [DEVICE]: "made-up-id", [NEEDS_YOU]: "on" },
    hostReady: host.promise,
  });

  Push.openPush();
  Push.switchNotifications("turnEnded", true);
  await vi.advanceTimersByTimeAsync(1_000);
  assert.strictEqual(Store.notifyAsking.value, true);
  host.resolve();
  await vi.waitFor(() => assert.strictEqual(Store.notifyAsking.value, false));

  assert.strictEqual(asked(), 1);
  const once = ["/subscriptions/check", "/subscriptions"];
  assert.deepStrictEqual(posted, [...once, ...once]);
});

test("a press while the work of another runs stores and posts nothing", async () => {
  const host = Promise.withResolvers<void>();
  const { values, posted, holds, Push, Store } = await loadedWith({
    hostReady: host.promise,
  });

  Push.switchNotifications("needsYou", true);
  const stored = new Map(values);
  Push.switchNotifications("turnEnded", true);
  Push.switchNotifications("needsYou", false);

  assert.deepStrictEqual(values, stored);
  assert.strictEqual(Store.notifyAsking.value, true);
  host.resolve();
  await vi.waitFor(() => assert.strictEqual(Store.notifyAsking.value, false));

  assert.deepStrictEqual(posted, ["/subscriptions/check", "/subscriptions"]);
  assert.strictEqual(holds(), true);
  assert.strictEqual(values.get(DEVICE), "made-up-id");
  assert.deepStrictEqual(Store.switchFacts.value?.on, {
    needsYou: true,
    turnEnded: false,
    reports: true,
  });
});

test("the record of notified things goes only with the last switch", async () => {
  const { values, Push } = await loadedWith({
    stored: {
      [NEEDS_YOU]: "on",
      "agent-board.turn-notifications": "on",
      [NOTIFIED]: "{}",
    },
  });

  Push.switchNotifications("needsYou", false);
  assert.strictEqual(values.get(NOTIFIED), "{}");
  Push.switchNotifications("turnEnded", false);
  assert.strictEqual(values.get(NOTIFIED), "{}");
  Push.switchNotifications("reports", false);
  assert.strictEqual(values.get(NOTIFIED), undefined);
});

test("the switch for reports is on until it is switched off, and only that is stored", async () => {
  const { values, Push, Store } = await loadedWith({});
  const stored = () => values.get("agent-board.report-notifications");

  assert.strictEqual(Store.storedSwitches().reports, true);
  Push.switchNotifications("reports", false);
  assert.strictEqual(stored(), "off");
  assert.strictEqual(Store.storedSwitches().reports, false);
  Push.switchNotifications("reports", true);
  await vi.waitFor(() => assert.strictEqual(Store.notifyAsking.value, false));
  assert.strictEqual(stored(), undefined);
  assert.strictEqual(Store.storedSwitches().reports, true);
});

test("a server without a switch for reports is asked once for what it holds", async () => {
  const { posted, Push, Store } = await loadedWith({
    stored: { [DEVICE]: "made-up-id", [NEEDS_YOU]: "on" },
    checked: { held: true, id: "made-up-id", needsYou: true, turnEnded: false },
  });
  /* A first opening subscribes this browser; the second finds the subscription and checks it. */
  Push.openPush();
  await vi.waitFor(() => assert.strictEqual(Store.pushOpening.value, null));
  posted.length = 0;

  Push.openPush();
  await vi.waitFor(() => assert.strictEqual(Store.pushOpening.value, null));

  assert.deepStrictEqual(posted, ["/subscriptions/check"]);
  assert.strictEqual(Store.storedSwitches().reports, true);
});
