/* The page reaches the server and the browser's storage through one place each, and holds its
   script and addresses in a form that does not depend on where it is served from. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

import {
  BOARD_READING,
  COMPONENTS,
  HISTORY_SCRIPT,
  inlineScripts,
  ITEM_PLACES,
  MOUNT_SCRIPT,
  OPEN_SESSION,
  OPENED_DEPLOY,
  OPENED_ROW,
  PAGE,
  PLACE_SCRIPT,
  REMEMBERED_STORE,
  SCRIPTS,
  SERVER_SCRIPT,
  TERMINAL_SCRIPT,
} from "./page-files.js";

function read(file) {
  return fs.readFileSync(file, "utf8");
}

const HTML = read(PAGE);

/* The one script of index.html runs before the page's modules, so it has no function of theirs to
   read storage with: it is left out of what follows. */
const SOURCES = [PAGE, ...SCRIPTS].map((file) => ({
  file: path.basename(file),
  text:
    file === PAGE
      ? inlineScripts(HTML).reduce((text, own) => text.replace(own, ""), HTML)
      : read(file),
}));

/* The text of a function that stands at the top level of `script`. */
function functionText(script, name) {
  const found = read(script).match(
    new RegExp(`^(?:export )?function ${name}\\([^]*?\\n}$`, "m"),
  );
  assert.ok(found, `${path.basename(script)} has no function ${name}`);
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

function assertOnlyInside(pattern, script, names) {
  assertOnlyInPlaces(pattern, [[script, names]]);
}

/* `places` holds pairs of a script and the names of its functions. */
function assertOnlyInPlaces(pattern, places) {
  const expected = places.flatMap(([script, names]) =>
    names.flatMap((name) => {
      const count = occurrences(functionText(script, name), pattern);
      assert.ok(count > 0, `${pattern} is missing in ${name}`);
      return Array(count).fill(path.basename(script));
    }),
  );
  assert.deepStrictEqual(filesWith(pattern).sort(), expected.sort());
}

test("the server is asked from one function", () => {
  assert.strictEqual(filesWith(/\bfetch\(/g).length, 1);
  assertOnlyInside(/\bfetch\(/g, SERVER_SCRIPT, ["request"]);
});

test("a socket is opened from one function", () => {
  assert.strictEqual(filesWith(/\bnew WebSocket\b/g).length, 1);
  assertOnlyInside(/\bnew WebSocket\b/g, TERMINAL_SCRIPT, ["openSocket"]);
});

test("a socket's scheme is chosen in one function", () => {
  assertOnlyInside(/\bwss?:\/\//g, SERVER_SCRIPT, ["terminalUrl"]);
});

test("the browser's storage is read and written by one pair of functions", () => {
  assertOnlyInside(/\blocalStorage\b/g, REMEMBERED_STORE, [
    "storedValue",
    "storeValue",
  ]);
});

test("the browser's history is changed and gone back in by one module", () => {
  const calls = /\bhistory\.(pushState|replaceState|back|forward|go)\(/g;
  assertOnlyInside(calls, HISTORY_SCRIPT, [
    "tellHistory",
    "addEntry",
    "replaceEntry",
    "markEntry",
    "takePairingCode",
  ]);
  assertOnlyInside(/\bhistory\.pushState\(/g, HISTORY_SCRIPT, ["addEntry"]);
});

test("only a tap, a key and the opening of the page add an entry", () => {
  assertOnlyInside(/(?<!function )\baddEntry\(/g, HISTORY_SCRIPT, [
    "tellHistory",
    "openHistory",
  ]);
  assertOnlyInPlaces(/\btellHistory\(\{\s*what: "opened"/g, [
    [
      MOUNT_SCRIPT,
      [
        "toggleSessionMenu",
        "openSettings",
        "openShortcuts",
        "showStartForm",
        "makeRoomForSheet",
      ],
    ],
    [OPENED_ROW, ["openRow"]],
    [OPENED_DEPLOY, ["openEntry"]],
  ]);
  assert.match(
    functionText(OPENED_ROW, "openRow"),
    /if \(by === "press"\) tellHistory\(\{ what: "opened"/,
  );
  assertOnlyInside(/^ +"entered",$/gm, OPEN_SESSION, ["openFromList"]);
  assertOnlyInside(/\btellHistory\(\{\s*what: "entered"/g, OPEN_SESSION, [
    "openDeploys",
  ]);
});

test("no code takes the document for what scrolls a view", () => {
  assert.deepStrictEqual(filesWith(/\bscrollingElement\b/g), []);
  assert.deepStrictEqual(
    filesWith(/\bwindow\.(scroll(X|Y|By|To)?|page[XY]Offset)\b/g),
    [],
  );
  functionText(PLACE_SCRIPT, "scrollerOf");
});

test("the command that marks an item done runs the program the board names", () => {
  assert.match(
    functionText(BOARD_READING, "applyBoard"),
    /takeIn\(board, "ready"\);/,
  );
  assert.match(
    functionText(BOARD_READING, "takeIn"),
    /BoardStore\.command\.value = str\(board\.command\);/,
  );
  assert.match(
    functionText(ITEM_PLACES, "agentControlOf"),
    /ItemRules\.doneCommand\(BoardStore\.command\.value, sid, item\.id\)/,
  );
});

test("index.html holds one script of its own, which sets the chosen look, and no handler", () => {
  const scripts = inlineScripts(HTML);
  assert.strictEqual(scripts.length, 1);
  assert.match(scripts[0], /"data-corners"/);
  assert.deepStrictEqual(HTML.match(/<[^>]*\son[a-z]+\s*=/gi), null);
});

test("the script of index.html reads the two keys of the look from storage and writes nothing", () => {
  const [script] = inlineScripts(HTML);
  const reads = [...script.matchAll(/\blocalStorage\.getItem\("([^"]*)"\)/g)];
  assert.deepStrictEqual(reads.map(([, key]) => key).sort(), [
    "agent-board.corners",
    "agent-board.theme",
  ]);
  assert.strictEqual(
    occurrences(script, /\b(?:local|session)Storage\b/g),
    reads.length,
  );
});

test("index.html names no address of the server's interface", () => {
  assert.ok(!HTML.includes("api/"));
});

test("every address of an asset in index.html but the script's source is relative", () => {
  const addresses = [...HTML.matchAll(/\s(?:src|href)="([^"]*)"/g)].map(
    ([, address]) => address,
  );
  assert.deepStrictEqual(
    addresses.filter((address) => /^(?:\/|[a-z][a-z0-9+.-]*:)/i.test(address)),
    ["/src/main.ts"],
  );
});

test("each handle between the columns is a named separator that Tab reaches and that names the column it sizes", () => {
  const components = SCRIPTS.filter((file) => path.dirname(file) === COMPONENTS)
    .map(read)
    .join("\n");
  const attributesOf = (pattern) => {
    const [tag] = components.match(pattern);
    return Object.fromEntries(
      [...tag.matchAll(/\s([a-z-]+)=(?:"([^"]*)"|\{(\w+)\})/g)].map(
        ([, name, text, expression]) => [name, text ?? expression],
      ),
    );
  };
  const separator = attributesOf(/<div\s[^>]*\brole="separator"[^>]*/);
  assert.strictEqual(separator.id, "id");
  assert.strictEqual(separator.tabindex, "0");
  assert.strictEqual(separator["aria-orientation"], "vertical");
  assert.strictEqual(separator["aria-label"], "label");
  assert.strictEqual(separator["aria-controls"], "controls");
  const names = {
    "sessions-handle": "Width of the sessions list",
    divider: "Width of the reading view",
  };
  for (const [id, name] of Object.entries(names)) {
    const handle = attributesOf(
      new RegExp(`<Handle\\s[^>]*\\bid="${id}"[^>]*>`),
    );
    assert.strictEqual(handle.label, name);
    assert.ok(components.includes(` id="${handle.controls}"`));
  }
});
