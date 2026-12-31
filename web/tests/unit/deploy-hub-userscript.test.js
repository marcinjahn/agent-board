import assert from "node:assert";
import fs from "node:fs";
import vm from "node:vm";
import { test } from "vitest";

import { USERSCRIPT } from "./page-files.js";

const SOURCE = fs.readFileSync(USERSCRIPT, "utf8");

const PULL = "/example-org/shop/pull/42";

class Element {
  constructor() {
    this.children = [];
    this.dataset = {};
    this.style = {};
    this.listeners = {};
    this.parentElement = null;
  }

  addEventListener(type, listener) {
    this.listeners[type] = listener;
  }

  append(child) {
    child.parentElement = this;
    this.children.push(child);
  }

  replaceChildren(...children) {
    this.children = [];
    children.forEach((child) => this.append(child));
  }

  insertAdjacentElement(_position, child) {
    this.append(child);
  }
}

// Runs the whole userscript on a pull request page that has no merge box, against a board
// server that gives the replies of `answer(method, request)` as {status, body}. The userscript
// manager keeps `token`, and `entered` is what is typed when the userscript asks.
async function install(answer, { token, entered = null } = {}) {
  const body = new Element();
  const opened = [];
  const requests = [];
  const alerts = [];
  const stored = new Map(token ? [["deviceToken", token]] : []);
  const commands = {};
  let poll;
  const settled = () => new Promise((resolve) => setImmediate(resolve));
  vm.runInNewContext(SOURCE, {
    location: { origin: "https://github.com", pathname: PULL },
    document: {
      body,
      hidden: false,
      addEventListener() {},
      createElement: () => new Element(),
      getElementById: (id) =>
        body.children.find((child) => child.id === id) || null,
      querySelector: () => null,
    },
    window: {
      open: (url) => opened.push(url),
      prompt: () => entered,
      alert: (text) => alerts.push(text),
    },
    GM_getValue: (key, fallback) => stored.get(key) ?? fallback,
    GM_setValue: (key, value) => stored.set(key, value),
    GM_registerMenuCommand: (name, run) => {
      commands[name] = run;
    },
    MutationObserver: class {
      observe() {}
    },
    setInterval: (callback) => {
      poll = callback;
    },
    GM_xmlhttpRequest: ({ method, url, headers, data, onload }) => {
      // Copied, as deepStrictEqual tells the script's objects from the test's.
      const request = {
        method,
        url,
        headers: { ...headers },
        body: data && JSON.parse(data),
      };
      requests.push(request);
      const reply = answer(method, request);
      queueMicrotask(() =>
        onload({
          status: reply.status,
          responseText: JSON.stringify(reply.body),
        }),
      );
    },
  });
  await settled();

  const drawn = () => body.children[0].children;
  return {
    opened,
    requests,
    alerts,
    token: () => stored.get("deviceToken"),
    async pair() {
      commands["Pair with the board"]();
      await settled();
    },
    button: () => drawn()[0].textContent,
    note: () => (drawn()[1] ? drawn()[1].textContent : ""),
    async click() {
      drawn()[0].listeners.click();
      await settled();
    },
    async poll() {
      poll();
      await settled();
    },
  };
}

function status(item, hubListening = true) {
  return { status: 200, body: { item, session: "hub-1", hubListening } };
}

function requested(typed) {
  return status({ status: "open", deployState: "requested", typed });
}

const WORDS = [
  ["sending", "Sending to the hub"],
  ["delivered", "The hub has it"],
  ["unconfirmed", "Sent, not confirmed. Send again on the board"],
  ["failed", "Not sent. Send again on the board"],
  [undefined, "Sent to deploy-hub"],
];

for (const [typed, words] of WORDS) {
  test(`a requested deployment typed as ${typed} says so and opens the board`, async () => {
    const methods = [];
    const page = await install((method) => {
      methods.push(method);
      return requested(typed);
    });

    assert.strictEqual(page.button(), words);
    await page.click();
    assert.deepStrictEqual(page.opened, ["http://127.0.0.1:7433/#hub-1"]);
    assert.deepStrictEqual(methods, ["GET"]);
  });
}

test("a deployment that has moved on says its state, however it was typed", async () => {
  const page = await install(() =>
    status({ status: "open", deployState: "queued", typed: "delivered" }),
  );

  assert.strictEqual(page.button(), "Queued in deploy-hub");
});

test("a button that would send says when no hub can be reached", async () => {
  const page = await install(() => status(null, false));

  assert.strictEqual(
    page.note(),
    "No deploy hub can be reached. Start one with /deploy-hub.",
  );
});

test("a refused id stays on show over later polls until the next send", async () => {
  let refuse = true;
  const page = await install((method) => {
    if (method === "GET") return status(null);
    if (!refuse) return requested("sending");
    return {
      status: 409,
      body: {
        error:
          "deploy-shop-42 is already used for another address on this board",
      },
    };
  });
  const refusal =
    "Not sent: deploy-shop-42 is already used for another address on this board.";

  await page.click();
  assert.strictEqual(page.note(), refusal);
  await page.poll();
  assert.strictEqual(page.note(), refusal);

  refuse = false;
  await page.click();
  assert.strictEqual(page.button(), "Sending to the hub");
  assert.strictEqual(page.note(), "");
});

test("any other failed send is cleared by the next poll", async () => {
  const page = await install((method) =>
    method === "GET"
      ? status(null)
      : { status: 500, body: { error: "the board could not be written" } },
  );

  await page.click();
  assert.strictEqual(page.note(), "the board could not be written");
  await page.poll();
  assert.strictEqual(page.note(), "");
});

const JSON_ONLY = { "Content-Type": "application/json" };
const TOKEN = "abd_example";
const PAIRED = { ...JSON_ONLY, Authorization: `Bearer ${TOKEN}` };
const NO_LONGER_PAIRED = "This browser is no longer paired with the board.";

function redeemed() {
  return { status: 200, body: { token: TOKEN, name: "GitHub userscript" } };
}

function refusesToken(_method, request) {
  return request.headers.Authorization
    ? { status: 401, body: { error: "this device is not paired" } }
    : status(null);
}

const headersOf = (requests) => requests.map((request) => request.headers);

test("an unpaired userscript sends no token", async () => {
  const page = await install(() => status(null));

  await page.click();

  assert.deepStrictEqual(headersOf(page.requests), [JSON_ONLY, JSON_ONLY]);
});

test("a paired userscript sends its token with every request", async () => {
  const page = await install(() => status(null), { token: TOKEN });

  await page.click();

  assert.deepStrictEqual(headersOf(page.requests), [PAIRED, PAIRED]);
});

for (const [what, entered] of [
  ["code", " ABCD-EFGH "],
  ["link", "https://board.example/#pair=ABCD-EFGH"],
]) {
  test(`pairing with a ${what} redeems it without a token and keeps the one it gets`, async () => {
    const page = await install(
      (_method, request) =>
        request.url.endsWith("/redeem") ? redeemed() : status(null),
      { token: "abd_earlier", entered },
    );
    page.requests.length = 0;

    await page.pair();

    assert.deepStrictEqual(page.requests[0], {
      method: "POST",
      url: "http://127.0.0.1:7433/api/pairing-codes/redeem",
      headers: JSON_ONLY,
      body: { code: "ABCD-EFGH", name: "GitHub userscript" },
    });
    assert.strictEqual(page.token(), TOKEN);
    assert.deepStrictEqual(page.alerts, [
      "This browser is paired as GitHub userscript.",
    ]);
    assert.deepStrictEqual(headersOf(page.requests.slice(1)), [PAIRED]);
  });
}

test("a refused pairing code is told in the server's words", async () => {
  const page = await install(
    (_method, request) =>
      request.url.endsWith("/redeem")
        ? { status: 400, body: { error: "this pairing code is wrong" } }
        : status(null),
    { entered: "ABCD-EFGH" },
  );

  await page.pair();

  assert.deepStrictEqual(page.alerts, [
    "Not paired: this pairing code is wrong",
  ]);
  assert.strictEqual(page.token(), undefined);
});

test("asking for a code and getting none sends nothing", async () => {
  const page = await install(() => status(null));

  await page.pair();

  assert.strictEqual(page.requests.length, 1);
  assert.deepStrictEqual(page.alerts, []);
});

test("a refused token is forgotten and the request made once more without it", async () => {
  const page = await install(refusesToken, { token: TOKEN });

  assert.deepStrictEqual(headersOf(page.requests), [PAIRED, JSON_ONLY]);
  assert.strictEqual(page.token(), "");
  assert.strictEqual(page.note(), NO_LONGER_PAIRED);

  await page.poll();

  assert.deepStrictEqual(headersOf(page.requests.slice(2)), [JSON_ONLY]);
  assert.strictEqual(page.note(), NO_LONGER_PAIRED);
});

test("a request refused without a token is not repeated", async () => {
  const page = await install(() => ({
    status: 401,
    body: { error: "pair this device first" },
  }));

  assert.strictEqual(page.requests.length, 1);
  assert.strictEqual(page.note(), "pair this device first");
});
