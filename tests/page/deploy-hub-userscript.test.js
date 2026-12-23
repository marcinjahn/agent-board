"use strict";

const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SOURCE = fs.readFileSync(
  path.join(__dirname, "..", "..", "deploy-hub.user.js"),
  "utf8",
);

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
// server that gives the replies of `answer(method)` as {status, body}.
async function install(answer) {
  const body = new Element();
  const opened = [];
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
    window: { open: (url) => opened.push(url) },
    MutationObserver: class {
      observe() {}
    },
    setInterval: (callback) => {
      poll = callback;
    },
    GM_xmlhttpRequest: ({ method, onload }) => {
      const reply = answer(method);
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
