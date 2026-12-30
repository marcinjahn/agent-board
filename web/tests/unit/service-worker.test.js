import assert from "node:assert";
import fs from "node:fs";
import vm from "node:vm";
import { test } from "vitest";

import { SERVICE_WORKER } from "./page-files.js";

const SOURCE = fs.readFileSync(SERVICE_WORKER, "utf8");

const ORIGIN = "https://mypc.tail1234.ts.net";
const SCOPE = ORIGIN + "/";

/* What the worker hands over belongs to its own realm and would equal nothing of this one. */
function copy(value) {
  return JSON.parse(JSON.stringify(value));
}

/* A window of the origin, which records what the worker does with it. */
function windowClient(url, state) {
  const client = {
    url,
    focused: false,
    visibilityState: "hidden",
    focusRefused: false,
    focusCalls: 0,
    messages: [],
    focus() {
      client.focusCalls += 1;
      return client.focusRefused
        ? Promise.reject(new Error("not allowed"))
        : Promise.resolve(client);
    },
    postMessage(message) {
      client.messages.push(copy(message));
    },
    ...state,
  };
  return client;
}

/* The worker run in a made-up scope, with the windows it finds. */
function worker(windows = []) {
  const listeners = {};
  const calls = {
    shown: [],
    opened: [],
    matched: [],
    skipWaiting: 0,
    claim: 0,
  };
  const scope = {
    URL,
    addEventListener(type, listener) {
      listeners[type] = listener;
    },
    skipWaiting() {
      calls.skipWaiting += 1;
      return Promise.resolve();
    },
    registration: {
      scope: SCOPE,
      showNotification(title, options) {
        calls.shown.push(copy({ title, ...options }));
        return Promise.resolve();
      },
    },
    clients: {
      claim() {
        calls.claim += 1;
        return Promise.resolve();
      },
      matchAll(options) {
        calls.matched.push(copy(options));
        return Promise.resolve(windows);
      },
      openWindow(url) {
        calls.opened.push(url);
        return Promise.resolve(null);
      },
    },
  };
  scope.self = scope;
  vm.runInNewContext(SOURCE, scope);

  /* Resolves when what the event waits for is done. */
  async function dispatch(type, event) {
    const waited = [];
    listeners[type]({ ...event, waitUntil: (promise) => waited.push(promise) });
    await Promise.all(waited);
    return waited.length;
  }

  return {
    calls,
    listeners,
    dispatch,
    push(text) {
      const data = text === null ? null : { json: () => JSON.parse(text) };
      return dispatch("push", { data });
    },
    async tap(data) {
      const notification = {
        data,
        closed: false,
        close() {
          notification.closed = true;
        },
      };
      await dispatch("notificationclick", { notification });
      return notification;
    },
  };
}

/* A message as the server writes it. */
function message({ title, body, tag, sid, view, item, navigate }) {
  return JSON.stringify({
    web_push: 8030,
    notification: { title, body, navigate, tag },
    sid,
    view,
    item,
    tag,
  });
}

const ITEM = {
  title: "Fix the build",
  body: "About a",
  tag: "agent-board s 1 a",
  sid: "s 1",
  view: null,
  item: "a",
  navigate: ORIGIN + "/#s%201/item/a",
};

const TAPPED = {
  sid: "s 1",
  view: null,
  item: "a",
  navigate: ORIGIN + "/#s%201/item/a",
};
const POSTED = {
  type: "agent-board-notification",
  sid: "s 1",
  view: null,
  item: "a",
};

async function shownFor(text) {
  const run = worker();
  assert.strictEqual(await run.push(text), 1);
  assert.strictEqual(run.calls.shown.length, 1);
  return run.calls.shown[0];
}

test("a session's notice is shown as it was sent", async () => {
  assert.deepStrictEqual(await shownFor(message(ITEM)), {
    title: "Fix the build",
    body: "About a",
    tag: "agent-board s 1 a",
    renotify: true,
    data: {
      sid: "s 1",
      view: null,
      item: "a",
      navigate: ORIGIN + "/#s%201/item/a",
    },
  });
});

test("a block's notice keeps the view a tap opens and names no item", async () => {
  const navigate = ORIGIN + "/#s%201/control";

  const shown = await shownFor(
    message({ ...ITEM, view: "control", item: undefined, navigate }),
  );

  assert.deepStrictEqual(shown.data, {
    sid: "s 1",
    view: "control",
    item: null,
    navigate,
  });
});

test("the test message says that the app showed it", async () => {
  const shown = await shownFor(
    message({
      title: "Test notification",
      body: "From the board",
      tag: "agent-board test",
      sid: null,
      view: null,
      navigate: SCOPE,
    }),
  );

  assert.strictEqual(shown.title, "Test notification");
  assert.strictEqual(shown.body, "From the board (shown by the app)");
});

for (const [name, text] of [
  ["a push without data", null],
  ["a push with broken JSON", "{"],
  ["a push of JSON that is no message", "null"],
  ["a message without a title", message({ ...ITEM, title: undefined })],
  ["a message with an empty title", message({ ...ITEM, title: "" })],
]) {
  test(`${name} still shows a notification`, async () => {
    assert.deepStrictEqual(await shownFor(text), {
      title: "Something may need you",
      body: "Open the board to see what.",
      tag: "agent-board",
      renotify: true,
      data: { sid: null, view: null, item: null, navigate: null },
    });
  });
}

test("a message without a tag is shown under the board's", async () => {
  const shown = await shownFor(message({ ...ITEM, tag: undefined }));

  assert.strictEqual(shown.title, "Fix the build");
  assert.strictEqual(shown.tag, "agent-board");
});

test("a tap closes the notification and tells the focused window", async () => {
  const visible = windowClient(SCOPE, { visibilityState: "visible" });
  const focused = windowClient(SCOPE + "#other", { focused: true });
  const run = worker([windowClient(SCOPE), visible, focused]);

  const notification = await run.tap(TAPPED);

  assert.ok(notification.closed);
  assert.deepStrictEqual(run.calls.matched, [
    { type: "window", includeUncontrolled: true },
  ]);
  assert.strictEqual(focused.focusCalls, 1);
  assert.deepStrictEqual(focused.messages, [POSTED]);
  assert.deepStrictEqual(visible.messages, []);
  assert.deepStrictEqual(run.calls.opened, []);
});

test("a tap on a notice without an item names none to the window", async () => {
  const board = windowClient(SCOPE, { focused: true });

  await worker([board]).tap({ sid: "s 1", view: "control", navigate: null });

  assert.deepStrictEqual(board.messages, [
    { ...POSTED, view: "control", item: null },
  ]);
});

test("without a focused window a tap takes a visible one", async () => {
  const hidden = windowClient(SCOPE);
  const visible = windowClient(SCOPE, { visibilityState: "visible" });
  const run = worker([hidden, visible]);

  await run.tap(TAPPED);

  assert.strictEqual(visible.focusCalls, 1);
  assert.deepStrictEqual(visible.messages, [POSTED]);
  assert.deepStrictEqual(hidden.messages, []);
});

test("of several hidden windows a tap takes the first", async () => {
  const first = windowClient(SCOPE);
  const second = windowClient(SCOPE);
  const run = worker([first, second]);

  await run.tap(TAPPED);

  assert.deepStrictEqual(first.messages, [POSTED]);
  assert.deepStrictEqual(second.messages, []);
  assert.strictEqual(second.focusCalls, 0);
});

test("a window is told of a tap when it may not be focused", async () => {
  const board = windowClient(SCOPE, { focusRefused: true });
  const run = worker([board]);

  await run.tap(TAPPED);

  assert.deepStrictEqual(board.messages, [POSTED]);
  assert.deepStrictEqual(run.calls.opened, []);
});

test("with no window a tap opens the notice's address", async () => {
  const run = worker();

  await run.tap(TAPPED);

  assert.deepStrictEqual(run.calls.opened, [TAPPED.navigate]);
});

for (const [name, item, navigate] of [
  ["a deploy that waits", "shop-42", ORIGIN + "/#deploys/shop-42"],
  ["a hub to accept", undefined, ORIGIN + "/#deploys"],
]) {
  test(`the notice of ${name} opens it in the open window or in a new one`, async () => {
    const { data } = await shownFor(
      message({
        title: "Deploys",
        body: "It waits.",
        tag: "agent-board deploys key",
        sid: "deploys",
        view: null,
        item,
        navigate,
      }),
    );

    const board = windowClient(SCOPE, { focused: true });
    await worker([board]).tap(data);
    assert.deepStrictEqual(board.messages, [
      { ...POSTED, sid: "deploys", item: item ?? null },
    ]);

    const closed = worker();
    await closed.tap(data);
    assert.deepStrictEqual(closed.calls.opened, [navigate]);
  });
}

test("a window of another path is not the board", async () => {
  const other = windowClient(SCOPE + "docs", { focused: true });
  const run = worker([other]);

  await run.tap(TAPPED);

  assert.strictEqual(other.focusCalls, 0);
  assert.deepStrictEqual(other.messages, []);
  assert.deepStrictEqual(run.calls.opened, [TAPPED.navigate]);
});

for (const [name, data] of [
  ["another origin", { navigate: "https://board.check.test/#s%201" }],
  ["no origin", { navigate: "/#s%201" }],
  ["no address", { navigate: null }],
  ["no data", null],
]) {
  test(`a tap on a notice with ${name} opens the board`, async () => {
    const run = worker();

    await run.tap(data);

    assert.deepStrictEqual(run.calls.opened, [SCOPE]);
  });
}

test("a new version takes over at once", async () => {
  const run = worker();

  await run.dispatch("install", {});
  assert.strictEqual(run.calls.skipWaiting, 1);

  assert.strictEqual(await run.dispatch("activate", {}), 1);
  assert.strictEqual(run.calls.claim, 1);
});

test("the worker leaves every request to the browser", () => {
  assert.deepStrictEqual(Object.keys(worker().listeners).sort(), [
    "activate",
    "install",
    "notificationclick",
    "push",
  ]);
});
