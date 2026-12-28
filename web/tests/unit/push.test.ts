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

const MAY_SUBSCRIBE = {
  status: 200,
  body: { on: true, publicKey: PUBLIC_KEY, maySubscribe: true },
};

/* A browser that was subscribed by an earlier press and has only the switch for reports on. */
const SUBSCRIBED = { stored: { [DEVICE]: "made-up-id" }, subscribed: true };

/* The module in a browser that holds `stored` and, if `subscribed`, a subscription. `host` is the
   answer to `GET api/push`, given once `hostReady` is, and `answer` that to each request below it;
   a request whose path is `away` does not reach the host. `subscribe` is the push service's. The
   browser allows notifications unless `permission` is "default", and then refuses when asked. */
async function loadedWith({
  stored = {},
  host = MAY_SUBSCRIBE,
  away = () => false,
  answer = () => ({ status: 200, body: { id: "made-up-id" } }),
  checked = { held: false },
  checkStatus = 200,
  hostReady,
  subscribe,
  subscribed = false,
  permission = "granted",
}: {
  stored?: Record<string, string>;
  host?: Answer;
  away?: (path: string) => boolean;
  answer?: (path: string) => Answer;
  /* What the host answers to a check, and with which status. */
  checked?: object;
  checkStatus?: number;
  subscribed?: boolean;
  permission?: NotificationPermission;
  hostReady?: Promise<void>;
  subscribe?: () => Promise<never>;
}) {
  const values = new Map(Object.entries(stored));
  const posted: string[] = [];
  let asked = 0;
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
  let held: object | null = subscribed ? subscription : null;
  const registration = {
    pushManager: {
      getSubscription: async () => held,
      subscribe: subscribe ?? (async () => (held = subscription)),
    },
  };
  const Notification = {
    permission,
    requestPermission: async () => "denied",
  };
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
    if (away(path)) throw new TypeError("Failed to fetch");
    if (path === "") {
      asked++;
      await hostReady;
      return Response.json(host.body, { status: host.status });
    }
    posted.push(path);
    const { status, body } = path.endsWith("/check")
      ? { status: checkStatus, body: checked }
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
  assert.deepStrictEqual(Store.pendingSwitch.value, {
    name: "needsYou",
    on: true,
  });
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));

  assert.deepStrictEqual(Store.pushFailure.value, {
    cause: "press",
    on: true,
    status: 403,
    sentence: "not from here",
  });
  assert.strictEqual(holds(), false);
  assert.strictEqual(values.get(DEVICE), undefined);
  assert.strictEqual(values.get(NEEDS_YOU), undefined);
  assert.deepStrictEqual(Store.switchFacts.value?.on, {
    needsYou: false,
    turnEnded: false,
    reports: true,
  });
});

test("a host that refuses a device it held ends its subscription, and its reason is kept", async () => {
  const { values, holds, Push, Store } = await loadedWith({
    ...SUBSCRIBED,
    checkStatus: 403,
    checked: { error: "not from here" },
  });

  Push.switchNotifications("needsYou", true);
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));

  assert.deepStrictEqual(Store.pushFailure.value, {
    cause: "press",
    on: true,
    status: 403,
    sentence: "not from here",
  });
  assert.strictEqual(holds(), false);
  assert.strictEqual(values.get(DEVICE), undefined);
  assert.strictEqual(Store.switchFacts.value?.on.needsYou, false);
});

test("a switching on that finds the host away says so and keeps the subscription", async () => {
  const { values, holds, Push, Store } = await loadedWith({
    ...SUBSCRIBED,
    away: (path) => path !== "",
  });

  Push.switchNotifications("needsYou", true);
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));

  assert.deepStrictEqual(Store.pushFailure.value, {
    cause: "press",
    on: true,
    status: 0,
    sentence: "",
  });
  assert.strictEqual(holds(), true);
  assert.strictEqual(values.get(DEVICE), "made-up-id");
  assert.strictEqual(Store.switchFacts.value?.on.needsYou, false);
});

test("a switching on that fails at the host without a sentence keeps its status", async () => {
  const { values, Push, Store } = await loadedWith({
    ...SUBSCRIBED,
    checkStatus: 500,
    checked: {},
  });

  Push.switchNotifications("needsYou", true);
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));

  assert.deepStrictEqual(Store.pushFailure.value, {
    cause: "press",
    on: true,
    status: 500,
    sentence: "",
  });
  assert.strictEqual(values.get(DEVICE), "made-up-id");
  assert.strictEqual(Store.switchFacts.value?.on.needsYou, false);
});

test("a switching on that cannot ask the host for its key says so", async () => {
  const { posted, Push, Store } = await loadedWith({ away: () => true });

  Push.switchNotifications("needsYou", true);
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));

  assert.deepStrictEqual(Store.pushFailure.value, {
    cause: "press",
    on: true,
    status: 0,
    sentence: "",
  });
  assert.strictEqual(Store.switchFacts.value?.on.needsYou, false);
  assert.deepStrictEqual(posted, []);
});

test("a switching on that is refused the host's key keeps the host's reason", async () => {
  const { posted, Push, Store } = await loadedWith({
    host: { status: 503, body: { error: "the keys cannot be read" } },
  });

  Push.switchNotifications("needsYou", true);
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));

  assert.deepStrictEqual(Store.pushFailure.value, {
    cause: "press",
    on: true,
    status: 503,
    sentence: "the keys cannot be read",
  });
  assert.strictEqual(Store.switchFacts.value?.on.needsYou, false);
  assert.deepStrictEqual(posted, []);
});

test("a browser that fails to subscribe leaves the switch off and is kept as the reason", async () => {
  const { Push, Store } = await loadedWith({
    subscribe: () => Promise.reject(new Error("made-up failure")),
  });

  Push.switchNotifications("needsYou", true);
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));

  assert.deepStrictEqual(Store.pushFailure.value, {
    cause: "press",
    on: true,
    status: null,
    sentence: "",
  });
  assert.strictEqual(Store.switchFacts.value?.on.needsYou, false);
});

test("the next press clears why the last one failed", async () => {
  let reached = false;
  const { Push, Store } = await loadedWith({ away: () => !reached });
  Push.switchNotifications("needsYou", true);
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));
  assert.ok(Store.pushFailure.value);

  reached = true;
  Push.switchNotifications("needsYou", true);
  assert.strictEqual(Store.pushFailure.value, null);
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));

  assert.strictEqual(Store.pushFailure.value, null);
  assert.strictEqual(Store.switchFacts.value?.on.needsYou, true);
});

test("a switching off that the host does not take leaves the switch on", async () => {
  const { values, Push, Store } = await loadedWith({
    stored: { [DEVICE]: "made-up-id", [NEEDS_YOU]: "on" },
    subscribed: true,
    checkStatus: 500,
  });

  Push.switchNotifications("needsYou", false);
  assert.deepStrictEqual(Store.pendingSwitch.value, {
    name: "needsYou",
    on: false,
  });
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));

  assert.strictEqual(values.get(NEEDS_YOU), "on");
  assert.strictEqual(Store.switchFacts.value?.on.needsYou, true);
  assert.deepStrictEqual(Store.pushFailure.value, {
    cause: "press",
    on: false,
    status: 500,
    sentence: "",
  });
});

test("a permission that is refused leaves the switch off", async () => {
  const { values, posted, Push, Store } = await loadedWith({
    permission: "default",
  });

  Push.switchNotifications("needsYou", true);
  assert.deepStrictEqual(Store.pendingSwitch.value, {
    name: "needsYou",
    on: true,
  });
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));

  assert.strictEqual(values.get(NEEDS_YOU), undefined);
  assert.strictEqual(Store.switchFacts.value?.on.needsYou, false);
  assert.deepStrictEqual(posted, []);
  assert.strictEqual(Store.pushFailure.value, null);
});

test("a push service that never answers frees the switches after its time", async () => {
  const { Push, Store } = await loadedWith({
    subscribe: () => new Promise(() => {}),
  });

  Push.switchNotifications("needsYou", true);
  await vi.advanceTimersByTimeAsync(29_000);
  assert.ok(Store.pendingSwitch.value);
  await vi.advanceTimersByTimeAsync(2_000);

  assert.strictEqual(Store.pendingSwitch.value, null);
  assert.deepStrictEqual(Store.pushFailure.value, {
    cause: "press",
    on: true,
    status: null,
    sentence: "",
  });
  assert.strictEqual(Store.switchFacts.value?.on.needsYou, false);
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

test("a browser that fails to subscribe as the page opens is kept without a reason", async () => {
  const { values, Push, Store } = await loadedWith({
    stored: { [DEVICE]: "made-up-id" },
    subscribe: () => Promise.reject(new Error("made-up failure")),
  });

  Push.openPush();
  await vi.waitFor(() => assert.strictEqual(Store.pushOpening.value, null));

  assert.deepStrictEqual(Store.pushFailure.value, {
    reason: "",
    cause: "opening",
  });
  assert.strictEqual(values.get(DEVICE), "made-up-id");
});

test.each([
  [
    "is away",
    { away: (path: string) => path !== "" },
    "could not reach the board",
  ],
  ["fails without a sentence", { checkStatus: 500, checked: {} }, "HTTP 500"],
  ["refuses without a sentence", { checkStatus: 403, checked: {} }, "HTTP 403"],
  [
    "fails with a sentence",
    { checkStatus: 503, checked: { error: "the store is full" } },
    "the store is full",
  ],
])(
  "a host that %s as an unsubscribed browser opens the page is kept as the reason",
  async (_name, host, reason) => {
    const { Push, Store } = await loadedWith({
      stored: { [DEVICE]: "made-up-id" },
      ...host,
    });

    Push.openPush();
    await vi.waitFor(() => assert.strictEqual(Store.pushOpening.value, null));

    assert.deepStrictEqual(Store.pushFailure.value, {
      reason,
      cause: "opening",
    });
  },
);

test("a host that is away or failing as the page opens goes unsaid while the device is subscribed", async () => {
  for (const failing of [
    { away: () => true },
    { away: (path: string) => path !== "" },
    { checkStatus: 500 },
    { host: { status: 500, body: {} } },
  ]) {
    vi.resetModules();
    const { values, Push, Store } = await loadedWith({
      ...SUBSCRIBED,
      ...failing,
    });

    Push.openPush();
    await vi.waitFor(() => assert.strictEqual(Store.pushOpening.value, null));

    assert.strictEqual(Store.pushFailure.value, null);
    assert.strictEqual(values.get(DEVICE), "made-up-id");
  }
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
  assert.ok(Store.pendingSwitch.value);
  host.resolve();
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));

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
  assert.deepStrictEqual(Store.pendingSwitch.value, {
    name: "needsYou",
    on: true,
  });
  host.resolve();
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));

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
  await vi.waitFor(() => assert.strictEqual(Store.pendingSwitch.value, null));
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
