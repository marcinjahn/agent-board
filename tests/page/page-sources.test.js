"use strict";

/* The page reaches the server and the browser's storage through one place each, and holds its
   script and addresses in a form that does not depend on where it is served from. */

const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.join(__dirname, "..", "..");

function read(file) {
  return fs.readFileSync(path.join(ROOT, file), "utf8");
}

const HTML = read("board.html");

/* The scripts board.html loads and every view module; the vendored emulator is not the page's. */
const SCRIPTS = [
  ...new Set([
    ...[...HTML.matchAll(/<script src="([^"]+)"/g)]
      .map(([, src]) => src)
      .filter((src) => src !== "xterm.js"),
    ...fs.readdirSync(path.join(ROOT, "views")).map((file) => `views/${file}`),
  ]),
];

const SOURCES = ["board.html", ...SCRIPTS].map((file) => ({
  file,
  text: read(file),
}));

/* The text of a function that stands directly in the closure of board.js. */
function functionText(name) {
  const found = read("board.js").match(
    new RegExp(`^  function ${name}\\([^]*?\\n  }$`, "m"),
  );
  assert.ok(found, `board.js has no function ${name}`);
  return found[0];
}

function occurrences(text, pattern) {
  return [...text.matchAll(pattern)].length;
}

/* The files in which `pattern` occurs, once for every occurrence. */
function filesWith(pattern) {
  return SOURCES.flatMap(({ file, text }) =>
    Array(occurrences(text, pattern)).fill(file),
  );
}

function assertOnlyInside(pattern, names) {
  const inside = names.map((name) => occurrences(functionText(name), pattern));
  assert.ok(
    inside.every((count) => count > 0),
    `${pattern} is missing in one of ${names.join(", ")}`,
  );
  assert.deepStrictEqual(
    filesWith(pattern),
    Array(inside.reduce((sum, count) => sum + count, 0)).fill("board.js"),
  );
}

test("the server is asked from one function", () => {
  assert.strictEqual(filesWith(/\bfetch\(/g).length, 1);
  assertOnlyInside(/\bfetch\(/g, ["request"]);
});

test("a socket is opened from one function", () => {
  assert.strictEqual(filesWith(/\bnew WebSocket\b/g).length, 1);
  assertOnlyInside(/\bnew WebSocket\b/g, ["connectTerminal"]);
});

test("a terminal's address is secure exactly when the page's is", () => {
  const addressFrom = (location) =>
    new Function(
      "location",
      "serverAddress",
      "sessionPath",
      `${functionText("terminalUrl")}\nreturn terminalUrl("s1");`,
    )(
      location,
      (address) => address,
      (sid) => `sessions/${sid}`,
    );
  const cases = [
    [
      { protocol: "http:", host: "pc.lan:8080", pathname: "/" },
      "ws://pc.lan:8080/api/sessions/s1/terminal",
    ],
    [
      { protocol: "https:", host: "board.lan:8443", pathname: "/" },
      "wss://board.lan:8443/api/sessions/s1/terminal",
    ],
    [
      { protocol: "https:", host: "mypc.tail1234.ts.net", pathname: "/" },
      "wss://mypc.tail1234.ts.net/api/sessions/s1/terminal",
    ],
    [
      { protocol: "https:", host: "board.lan", pathname: "/tools/board.html" },
      "wss://board.lan/tools/api/sessions/s1/terminal",
    ],
  ];
  for (const [location, address] of cases) {
    assert.strictEqual(addressFrom(location), address);
  }
});

test("a socket's scheme is chosen in one function", () => {
  assertOnlyInside(/\bwss?:\/\//g, ["terminalUrl"]);
});

test("the browser's storage is read and written by one pair of functions", () => {
  assertOnlyInside(/\blocalStorage\b/g, ["storedValue", "storeValue"]);
});

test("what scrolls a view is named in one function", () => {
  assertOnlyInside(/\bdocument\.scrollingElement\b/g, ["scrollerOf"]);
  assert.deepStrictEqual(
    filesWith(/\bwindow\.(scroll(X|Y|By|To)?|page[XY]Offset)\b/g),
    [],
  );
});

test("the command that marks an item done runs the program the board names", () => {
  assert.match(functionText("applyBoard"), /S\.command = str\(board\.command\);/);
  assert.match(
    functionText("agentControlOf"),
    /ItemRules\.doneCommand\(S\.command, sid, item\.id\)/,
  );
});

test("board.html holds no script of its own", () => {
  const scripts = [...HTML.matchAll(/<script\b[^>]*>/g)].map(([tag]) => tag);
  assert.ok(scripts.length > 0);
  assert.deepStrictEqual(
    scripts.filter((tag) => !/\ssrc="/.test(tag)),
    [],
  );
  assert.deepStrictEqual(HTML.match(/<[^>]*\son[a-z]+\s*=/gi), null);
});

test("board.html names no address of the server's interface", () => {
  assert.ok(!HTML.includes("api/"));
});

test("every address of an asset in board.html is relative", () => {
  const addresses = [...HTML.matchAll(/\s(?:src|href)="([^"]*)"/g)].map(
    ([, address]) => address,
  );
  assert.ok(addresses.includes("board.js"));
  assert.deepStrictEqual(
    addresses.filter((address) => /^(?:\/|[a-z][a-z0-9+.-]*:)/i.test(address)),
    [],
  );
});

test("each handle between the columns is a named separator that Tab reaches and that names the column it sizes", () => {
  const handle = (id) => {
    const [tag] = HTML.match(new RegExp(`<div\\s[^>]*\\bid="${id}"[^>]*>`));
    return Object.fromEntries(
      [...tag.matchAll(/\s([a-z-]+)="([^"]*)"/g)].map(([, name, value]) => [
        name,
        value,
      ]),
    );
  };
  const names = {
    "sessions-handle": "Width of the sessions list",
    divider: "Width of the Decisions half",
  };
  for (const [id, name] of Object.entries(names)) {
    const attributes = handle(id);
    assert.strictEqual(attributes.role, "separator");
    assert.strictEqual(attributes.tabindex, "0");
    assert.strictEqual(attributes["aria-orientation"], "vertical");
    assert.strictEqual(attributes["aria-label"], name);
    assert.ok(HTML.includes(` id="${attributes["aria-controls"]}"`));
  }
});
