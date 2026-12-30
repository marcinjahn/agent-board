import assert from "node:assert";
import fs from "node:fs";
import vm from "node:vm";
import { test } from "vitest";

import { KEEP_PAGE, keptPagePrefix } from "../../src/rules/page-build.ts";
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

/* An answer of the host, whose body is read once, as a browser has it. */
function answerOf(
  body,
  { status = 200, content = "text/html", tag, ...rest } = {},
) {
  let used = false;
  const read = () => {
    if (used) throw new TypeError("the body was read before");
    used = true;
    return body;
  };
  const headers = new Headers({ "Content-Type": content + "; charset=utf-8" });
  if (tag) headers.set("ETag", tag);
  return {
    status,
    ok: status >= 200 && status < 300,
    redirected: false,
    type: "basic",
    headers,
    clone() {
      if (used) throw new TypeError("the body was read before");
      return answerOf(body, { status, content, tag, ...rest });
    },
    text: async () => read(),
    arrayBuffer: async () => new TextEncoder().encode(read()).buffer,
    ...rest,
  };
}

/* The caches of a device, which notes what is put into them. It stores nothing whose address
   `refuses` names. */
function madeUpDevice() {
  const stored = new Map();
  const device = {
    stored,
    puts: [],
    refuses: () => false,
    names: () => [...stored.keys()],
    addresses: () => [...stored.values()].flatMap((cache) => [...cache.keys()]),
    caches: {
      keys: async () => [...stored.keys()],
      delete: async (name) => stored.delete(name),
      match: async (address, { cacheName }) =>
        stored.get(cacheName)?.get(address)?.clone(),
      async open(name) {
        if (!stored.has(name)) stored.set(name, new Map());
        const cache = stored.get(name);
        return {
          async put(address, answer) {
            if (device.refuses(address)) throw new Error("QuotaExceededError");
            const whole = answer.clone();
            await answer.text();
            cache.set(address, whole);
            device.puts.push(address);
          },
        };
      },
    },
  };
  return device;
}

/* A host that serves `files`, by address, and is away without them. An entry that is a promise is
   answered once that is resolved. */
function madeUpHost(files = null) {
  const host = {
    files,
    asked: [],
    async fetch(request, options) {
      const address = typeof request === "string" ? request : request.url;
      host.asked.push({ address, cache: options?.cache });
      if (!host.files) throw new TypeError("Failed to fetch");
      const answer = await host.files[address];
      return answer ? answer.clone() : answerOf("", { status: 404 });
    },
  };
  return host;
}

/* The worker run in a made-up scope, with the windows it finds. */
function worker(
  windows = [],
  { scopeUrl = SCOPE, device = madeUpDevice(), host = madeUpHost() } = {},
) {
  const listeners = {};
  let timers = [];
  const calls = {
    shown: [],
    opened: [],
    matched: [],
    skipWaiting: 0,
    claim: 0,
  };
  const scope = {
    URL,
    AbortSignal,
    caches: device.caches,
    fetch: host.fetch,
    setTimeout(run, delay) {
      timers.push({ run, delay });
    },
    addEventListener(type, listener) {
      listeners[type] = listener;
    },
    skipWaiting() {
      calls.skipWaiting += 1;
      return Promise.resolve();
    },
    registration: {
      scope: scopeUrl,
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

  /* `answered` is undefined for a request that is left to the browser; `done` is what the event waits
     for. */
  function ask(
    address,
    { method = "GET", mode = "cors", destination = "" } = {},
  ) {
    const waited = [];
    let answered;
    listeners.fetch({
      request: { url: address, method, mode, destination },
      waitUntil: (promise) => waited.push(promise),
      respondWith(answer) {
        answered = Promise.resolve(answer);
      },
    });
    return { answered, done: Promise.all(waited) };
  }

  return {
    calls,
    listeners,
    dispatch,
    device,
    host,
    ask,
    open: (address = scopeUrl) => ask(address, { mode: "navigate" }),
    /* Has the timers run that are due after `delay`. */
    pass(delay) {
      const due = timers.filter((timer) => timer.delay <= delay);
      timers = timers.filter((timer) => timer.delay > delay);
      for (const { run } of due) run();
    },
    async keep() {
      const replies = [];
      const port = { postMessage: (reply) => replies.push(copy(reply)) };
      await dispatch("message", { data: { type: KEEP_PAGE }, ports: [port] });
      const results = replies.filter((reply) => "result" in reply);
      assert.strictEqual(results.length, 1);
      return results[0].result;
    },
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

/* ---------- the kept page ---------- */

/* A page build named `name` as the host at `scope` serves it. */
function pageBuild(name, { scope = SCOPE, tag } = {}) {
  const script = `${scope}assets/index-${name}.js`;
  const stylesheet = `${scope}assets/index-${name}.css`;
  const html = `<!doctype html><title>${name}</title>
    <script>const inline = '<script type="module" src="./no.js">';</script>
    <!-- <link rel="stylesheet" href="./no.css"> -->
    <link rel="icon" href="favicon.svg" />
    <script type="module" crossorigin src="./assets/index-${name}.js"></script>
    <link rel="stylesheet" crossorigin href="./assets/index-${name}.css">`;
  return {
    html,
    script,
    stylesheet,
    files: {
      [scope]: answerOf(html, { tag }),
      [script]: answerOf(`script ${name}`, { content: "text/javascript" }),
      [stylesheet]: answerOf(`style ${name}`, { content: "text/css" }),
    },
  };
}

const OLD = pageBuild("old");
const NEW = pageBuild("new");
const SCRIPT = { destination: "script" };

/* A worker on a device that holds the old page build, with the host serving `files` from then on. */
async function holdingOld(files = null) {
  const run = worker([], { host: madeUpHost(OLD.files) });
  assert.strictEqual(await run.keep(), "kept");
  run.host.files = files;
  run.device.puts.length = 0;
  run.host.asked.length = 0;
  return run;
}

/* Lets everything go on that waits for nothing but itself. */
const settled = () => new Promise((resolve) => setImmediate(resolve));

async function textOf({ answered }) {
  return (await answered).text();
}

/* What a page is shown that opens with the host away. */
async function shownWithoutHost(run) {
  run.host.files = null;
  return textOf(run.open());
}

for (const [name, address, request] of [
  ["a read of the API", "api/board", {}],
  ["a navigation into the API", "api/board", { mode: "navigate" }],
  ["a script below the API", "api/x.js", SCRIPT],
  ["a write to the API", "api/items", { method: "POST" }],
  ["a write to the page's own path", "", { method: "POST", mode: "navigate" }],
  ["a navigation to another path", "docs", { mode: "navigate" }],
  ["the page's own look at the document", "", {}],
  ["any other file", "symbols-v2-licences.txt", {}],
]) {
  test(`${name} is left to the browser and stored nowhere`, async () => {
    const run = await holdingOld(NEW.files);

    const { answered, done } = run.ask(SCOPE + address, request);
    await done;

    assert.strictEqual(answered, undefined);
    assert.deepStrictEqual(run.device.puts, []);
    assert.deepStrictEqual(run.host.asked, []);
  });
}

test("a request to another origin or outside the board's path is left to the browser", () => {
  const run = worker([], { scopeUrl: ORIGIN + "/a/" });

  for (const address of [
    "https://board.check.test/a/",
    ORIGIN + "/",
    ORIGIN + "/b/favicon.svg",
  ]) {
    assert.strictEqual(run.open(address).answered, undefined);
    assert.strictEqual(run.ask(address, SCRIPT).answered, undefined);
  }
});

test("an opened page gets the host's answer, which is then kept with the document put last", async () => {
  const run = await holdingOld(NEW.files);

  const opened = run.open();
  assert.strictEqual(await textOf(opened), NEW.html);
  await opened.done;

  assert.deepStrictEqual(run.host.asked[0], {
    address: SCOPE,
    cache: "no-cache",
  });
  assert.deepStrictEqual(run.device.puts, [NEW.script, NEW.stylesheet, SCOPE]);
  assert.strictEqual(run.device.names().length, 1);
  assert.strictEqual(await shownWithoutHost(run), NEW.html);
});

test("without the host the kept page opens with its script and stylesheet", async () => {
  const run = await holdingOld();

  assert.strictEqual(await textOf(run.open()), OLD.html);
  assert.strictEqual(await textOf(run.ask(OLD.script, SCRIPT)), "script old");
  assert.strictEqual(
    await textOf(run.ask(OLD.stylesheet, { destination: "style" })),
    "style old",
  );
  assert.deepStrictEqual(
    run.host.asked.map(({ address }) => address),
    [SCOPE],
  );
});

test("a script the kept page does not name comes from the network", async () => {
  const run = await holdingOld(NEW.files);

  assert.strictEqual(await textOf(run.ask(NEW.script, SCRIPT)), "script new");
});

for (const status of [500, 502, 503]) {
  test(`an answer with status ${status} gives the kept page`, async () => {
    const run = await holdingOld({ [SCOPE]: answerOf("away", { status }) });

    assert.strictEqual(await textOf(run.open()), OLD.html);
  });
}

test("a refusal of the host is passed on and leaves the kept page", async () => {
  const run = await holdingOld({ [SCOPE]: answerOf("no", { status: 403 }) });

  const opened = run.open();
  assert.strictEqual((await opened.answered).status, 403);
  await opened.done;

  assert.strictEqual(await shownWithoutHost(run), OLD.html);
});

test("without a kept page the host's own answer or failure is passed on", async () => {
  const run = worker([], {
    host: madeUpHost({ [SCOPE]: answerOf("away", { status: 502 }) }),
  });
  assert.strictEqual((await run.open().answered).status, 502);

  run.host.files = null;
  await assert.rejects(run.open().answered, /Failed to fetch/);
});

test("after a second the kept page is given, and the late answer is still kept", async () => {
  let arrive;
  const late = new Promise((resolve) => (arrive = resolve));
  const run = await holdingOld({ ...NEW.files, [SCOPE]: late });

  const opened = run.open();
  let given = null;
  opened.answered.then((answer) => (given = answer));
  run.pass(999);
  await settled();
  assert.strictEqual(given, null);
  run.pass(1000);
  assert.strictEqual(await textOf(opened), OLD.html);

  arrive(NEW.files[SCOPE]);
  await opened.done;
  /* The page that was given asks for its files only now, and the host has them no longer. */
  assert.strictEqual(await textOf(run.ask(OLD.script, SCRIPT)), "script old");
  assert.strictEqual(await shownWithoutHost(run), NEW.html);
});

test("without a kept page a slow host is waited for", async () => {
  let arrive;
  const late = new Promise((resolve) => (arrive = resolve));
  const run = worker([], { host: madeUpHost({ ...NEW.files, [SCOPE]: late }) });

  const opened = run.open();
  run.pass(1000);
  await settled();
  arrive(NEW.files[SCOPE]);

  assert.strictEqual(await textOf(opened), NEW.html);
});

test("an older answer that comes late does not replace the page build kept since", async () => {
  let arrive;
  const late = new Promise((resolve) => (arrive = resolve));
  const run = await holdingOld({ ...OLD.files, [SCOPE]: late });

  const opened = run.open();
  run.host.files = NEW.files;
  assert.strictEqual(await run.keep(), "kept");
  arrive(OLD.files[SCOPE]);
  await textOf(opened);
  await opened.done;

  assert.strictEqual(await shownWithoutHost(run), NEW.html);
});

const STYLESHEET_LINK = '<link rel="stylesheet" href="./assets/a.css">';
const MODULE_SCRIPT = '<script type="module" src="./assets/a.js"></script>';

for (const [name, document] of [
  ["a redirected document", answerOf(NEW.html, { redirected: true })],
  ["a document of another origin", answerOf(NEW.html, { type: "cors" })],
  ["text that is no HTML", answerOf(NEW.html, { content: "text/plain" })],
  ["a sign-in page", answerOf("<title>Sign in</title>")],
  ["a document without a stylesheet", answerOf(MODULE_SCRIPT)],
  ["a document without a module script", answerOf(STYLESHEET_LINK)],
  [
    "a document with two module scripts",
    answerOf(MODULE_SCRIPT + MODULE_SCRIPT + STYLESHEET_LINK),
  ],
  [
    "a document with a script of another origin",
    answerOf(
      '<script type="module" src="https://board.check.test/a.js"></script>' +
        STYLESHEET_LINK,
    ),
  ],
  [
    "a document with a script below the API",
    answerOf(
      '<script type="module" src="./api/a.js"></script>' + STYLESHEET_LINK,
    ),
  ],
]) {
  test(`${name} is passed on and not kept`, async () => {
    const run = await holdingOld({ ...NEW.files, [SCOPE]: document });

    const opened = run.open();
    assert.strictEqual(await textOf(opened), await document.clone().text());
    await opened.done;
    assert.strictEqual(await run.keep(), "unanswered");

    assert.deepStrictEqual(run.device.puts, []);
    assert.strictEqual(await shownWithoutHost(run), OLD.html);
  });
}

for (const [name, files] of [
  ["a script the host does not have", { [NEW.script]: undefined }],
  ["a stylesheet the host does not have", { [NEW.stylesheet]: undefined }],
  ["a document in the script's place", { [NEW.script]: answerOf("<html>") }],
  [
    "a redirected script",
    {
      [NEW.script]: answerOf("", {
        content: "text/javascript",
        redirected: true,
      }),
    },
  ],
]) {
  test(`${name} leaves the older kept page whole`, async () => {
    const run = await holdingOld({ ...NEW.files, ...files });

    assert.strictEqual(await run.keep(), "unanswered");

    assert.deepStrictEqual(run.device.puts, []);
    assert.strictEqual(run.device.names().length, 1);
    assert.strictEqual(await shownWithoutHost(run), OLD.html);
    assert.strictEqual(await textOf(run.ask(OLD.script, SCRIPT)), "script old");
  });
}

test("the page is told when the host is away, and the kept page stays", async () => {
  const run = await holdingOld();

  assert.strictEqual(await run.keep(), "unanswered");
  assert.strictEqual(await shownWithoutHost(run), OLD.html);
});

for (const [name, address] of [
  ["the script", NEW.script],
  ["the document", SCOPE],
]) {
  test(`a device that refuses ${name} is left without a kept page`, async () => {
    const run = await holdingOld(NEW.files);
    run.device.refuses = (asked) => asked === address;

    assert.strictEqual(await run.keep(), "refused");
    assert.deepStrictEqual(run.device.names(), []);

    let arrive;
    run.host.files = {
      ...NEW.files,
      [SCOPE]: new Promise((resolve) => (arrive = resolve)),
    };
    const opened = run.open();
    run.pass(1000);
    await settled();
    arrive(NEW.files[SCOPE]);
    assert.strictEqual(await textOf(opened), NEW.html);
  });
}

test("a page build that is kept already is not stored again", async () => {
  const run = await holdingOld(OLD.files);

  assert.strictEqual(await run.keep(), "kept");

  assert.deepStrictEqual(run.device.puts, []);
  assert.deepStrictEqual(
    run.host.asked.map(({ address }) => address),
    [SCOPE],
  );
});

test("the document's ETag tells page builds apart that name the same files", async () => {
  const first = pageBuild("old", { tag: '"1"' });
  const run = worker([], { host: madeUpHost(first.files) });
  assert.strictEqual(await run.keep(), "kept");
  run.device.puts.length = 0;

  /* A proxy that compresses the answer marks the same tag as weak. */
  run.host.files = pageBuild("old", { tag: 'W/"1"' }).files;
  assert.strictEqual(await run.keep(), "kept");
  assert.deepStrictEqual(run.device.puts, []);

  const changed = first.html + "<p>more</p>";
  run.host.files = {
    ...first.files,
    [SCOPE]: answerOf(changed, { tag: '"2"' }),
  };
  assert.strictEqual(await run.keep(), "kept");
  assert.strictEqual(run.device.names().length, 1);
  assert.strictEqual(await shownWithoutHost(run), changed);
});

test("two keeps at once store the page build once", async () => {
  const run = await holdingOld(NEW.files);

  assert.deepStrictEqual(await Promise.all([run.keep(), run.keep()]), [
    "kept",
    "kept",
  ]);

  assert.deepStrictEqual(run.device.puts, [NEW.script, NEW.stylesheet, SCOPE]);
  assert.strictEqual(run.device.names().length, 1);
});

/* The cache of the new page build as an interrupted keep or the browser's clearing leaves it. */
async function leaveHalf(run, files) {
  const cache = await run.device.caches.open(
    `${keptPagePrefix("/")}build:${NEW.script} ${NEW.stylesheet}`,
  );
  for (const [address, answer] of Object.entries(files))
    await cache.put(address, answer);
  run.device.puts.length = 0;
}

for (const [name, half] of [
  [
    "without its document",
    () => ({
      [NEW.script]: answerOf("half", { content: "text/javascript" }),
      [NEW.stylesheet]: answerOf("half", { content: "text/css" }),
    }),
  ],
  ["without its script", () => ({ [SCOPE]: answerOf(NEW.html) })],
]) {
  test(`a cache ${name} answers nothing and is made anew by the next keep`, async () => {
    const run = await holdingOld();
    await leaveHalf(run, half());

    assert.strictEqual(await shownWithoutHost(run), OLD.html);
    run.host.files = { ...NEW.files };
    assert.strictEqual(await textOf(run.ask(NEW.script, SCRIPT)), "script new");

    assert.strictEqual(await run.keep(), "kept");
    assert.strictEqual(run.device.names().length, 1);
    assert.strictEqual(await shownWithoutHost(run), NEW.html);
    assert.strictEqual(await textOf(run.ask(NEW.script, SCRIPT)), "script new");
  });
}

test("the kept page outlives the worker that kept it", async () => {
  const { device } = await holdingOld();

  assert.strictEqual(await shownWithoutHost(worker([], { device })), OLD.html);
});

test("a keep is acknowledged before the host is asked, and its result follows", async () => {
  let arrive;
  const document = new Promise((resolve) => (arrive = resolve));
  const run = worker([], {
    host: madeUpHost({ ...NEW.files, [SCOPE]: document }),
  });
  const replies = [];
  const port = {
    postMessage: (reply) =>
      replies.push({ ...reply, hostAsked: run.host.asked.length > 0 }),
  };

  const kept = run.dispatch("message", {
    data: { type: KEEP_PAGE },
    ports: [port],
  });
  await settled();
  assert.deepStrictEqual(replies, [{ acknowledged: true, hostAsked: false }]);

  arrive(NEW.files[SCOPE]);
  await kept;
  assert.deepStrictEqual(replies.slice(1), [
    { result: "kept", hostAsked: true },
  ]);
});

test("a message that asks for no keep is ignored", async () => {
  const run = worker([], { host: madeUpHost(NEW.files) });
  const port = { postMessage: () => assert.fail("answered") };

  for (const event of [
    { data: { type: "something else" }, ports: [port] },
    { data: null, ports: [port] },
    { data: { type: KEEP_PAGE }, ports: [] },
  ])
    assert.strictEqual(await run.dispatch("message", event), 0);

  assert.deepStrictEqual(run.host.asked, []);
});

/* ---------- the files with fixed names ---------- */

const FONT = SCOPE + "symbols-v2.ttf";

const fontAnswer = (text, options) =>
  answerOf(text, { content: "font/ttf", ...options });

/* A worker whose device holds the font "one". */
async function holdingFont(options) {
  const run = worker([], {
    host: madeUpHost({ [FONT]: fontAnswer("one", options) }),
  });
  const first = run.ask(FONT);
  assert.strictEqual(await textOf(first), "one");
  await first.done;
  run.device.puts.length = 0;
  return run;
}

test("a file with a fixed name is given from the device at once and renewed behind it", async () => {
  const run = await holdingFont();
  let arrive;
  run.host.files = { [FONT]: new Promise((resolve) => (arrive = resolve)) };

  const second = run.ask(FONT);
  assert.strictEqual(await textOf(second), "one");
  arrive(fontAnswer("two"));
  await second.done;

  run.host.files = null;
  assert.strictEqual(await textOf(run.ask(FONT)), "two");
});

for (const [name, files] of [
  ["a host that is away", null],
  ["a missing file", {}],
  ["a failing host", { [FONT]: fontAnswer("no", { status: 502 }) }],
  ["a redirect", { [FONT]: fontAnswer("no", { redirected: true }) }],
]) {
  test(`${name} does not replace a kept file with a fixed name`, async () => {
    const run = await holdingFont();
    run.host.files = files;

    const asked = run.ask(FONT);
    assert.strictEqual(await textOf(asked), "one");
    await asked.done;

    assert.deepStrictEqual(run.device.puts, []);
    assert.strictEqual(await textOf(run.ask(FONT)), "one");
  });
}

test("an unchanged file with a fixed name is not written again", async () => {
  const run = await holdingFont({ tag: '"1"' });

  await run.ask(FONT).done;

  assert.deepStrictEqual(run.device.puts, []);
});

test("a device that stores no file with a fixed name still gets the host's", async () => {
  const run = worker([], { host: madeUpHost({ [FONT]: fontAnswer("one") }) });
  run.device.refuses = () => true;

  const asked = run.ask(FONT);
  assert.strictEqual(await textOf(asked), "one");
  await asked.done;
});

test("a name with a query is no file with a fixed name", () => {
  assert.strictEqual(worker().ask(FONT + "?v=1").answered, undefined);
});

/* ---------- installing and taking over ---------- */

test("an installed worker holds the page, and no font nobody asked for", async () => {
  const run = worker([], { host: madeUpHost(NEW.files) });

  await run.dispatch("install", {});

  assert.deepStrictEqual(run.device.addresses(), [
    NEW.script,
    NEW.stylesheet,
    SCOPE,
  ]);
  assert.deepStrictEqual(
    run.host.asked.map(({ address }) => address),
    [SCOPE, NEW.script, NEW.stylesheet],
  );
  assert.strictEqual(await shownWithoutHost(run), NEW.html);
});

test("a worker installs without the host", async () => {
  const run = worker();

  assert.strictEqual(await run.dispatch("install", {}), 1);

  assert.deepStrictEqual(run.device.names(), []);
});

test("a worker waits ten seconds at most for the host when it installs", async () => {
  const run = worker([], {
    host: madeUpHost({ [SCOPE]: new Promise(() => {}) }),
  });
  let installed = false;

  const installing = run.dispatch("install", {}).then(() => (installed = true));
  run.pass(9999);
  await settled();
  assert.strictEqual(installed, false);
  run.pass(10000);
  await installing;
});

test("a worker that takes over deletes only this board's caches that it does not know", async () => {
  const run = await holdingOld();
  const [build] = run.device.names();
  const kept = [
    build,
    keptPagePrefix("/") + "files",
    keptPagePrefix("/a/") + "earlier",
    "another app",
  ];
  for (const name of [...kept, keptPagePrefix("/") + "earlier"])
    await run.device.caches.open(name);

  await run.dispatch("activate", {});

  assert.deepStrictEqual(run.device.names(), kept);
});

test("two boards of one origin keep their pages apart, under the names the page deletes by", async () => {
  const device = madeUpDevice();
  const scopeUrl = ORIGIN + "/a/";
  const below = pageBuild("below", { scope: scopeUrl });
  const icon = "favicon.svg";
  const root = worker([], {
    device,
    host: madeUpHost({ ...OLD.files, [SCOPE + icon]: answerOf("root icon") }),
  });
  const other = worker([], {
    device,
    scopeUrl,
    host: madeUpHost({
      ...below.files,
      [scopeUrl + icon]: answerOf("other icon"),
    }),
  });

  await root.keep();
  await root.ask(SCOPE + icon).done;
  const ofRoot = device.names();
  await other.keep();
  await other.ask(scopeUrl + icon).done;
  const ofOther = device.names().filter((name) => !ofRoot.includes(name));

  assert.strictEqual(ofRoot.length, 2);
  assert.strictEqual(ofOther.length, 2);
  assert.ok(ofRoot.every((name) => name.startsWith(keptPagePrefix("/"))));
  assert.ok(ofOther.every((name) => name.startsWith(keptPagePrefix("/a/"))));

  root.host.files = NEW.files;
  assert.strictEqual(await root.keep(), "kept");
  assert.strictEqual(await shownWithoutHost(root), NEW.html);
  assert.strictEqual(await shownWithoutHost(other), below.html);
});
