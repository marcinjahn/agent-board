import assert from "node:assert";
import { test } from "vitest";

import {
  buildName,
  comparisonDue,
  holdsReload,
  keptPagePrefix,
  mayReload,
  pageBuildIn,
  pageBuildOf,
} from "../../src/rules/page-build.ts";
import type { ReloadHolds, Unsent } from "../../src/rules/page-build.ts";

const BASE = "https://mypc.tail1234.ts.net/a/";
const SCRIPT =
  '<script type="module" crossorigin src="./assets/a.js"></script>';
const STYLESHEET = '<link rel="stylesheet" crossorigin href="./assets/a.css">';
const BUILD = {
  script: BASE + "assets/a.js",
  stylesheets: [BASE + "assets/a.css"],
};

test("a document's page build is its module script and its stylesheets, as whole addresses", () => {
  assert.deepStrictEqual(pageBuildIn(SCRIPT + STYLESHEET, BASE), BUILD);
  assert.deepStrictEqual(
    pageBuildIn(
      `<LINK href='assets/a.css' REL=stylesheet><script src=assets/a.js type=module></script>`,
      BASE + "#s1",
    ),
    BUILD,
  );
});

test("comments, inline scripts and other links name nothing of a page build", () => {
  const others = `<!-- ${SCRIPT} --><script>const text = '${STYLESHEET}';</script>
    <link rel="icon" href="favicon.svg"><script src="./plain.js"></script>`;

  assert.deepStrictEqual(
    pageBuildIn(others + SCRIPT + STYLESHEET, BASE),
    BUILD,
  );
});

for (const [name, html] of [
  ["a sign-in page", "<title>Sign in</title>"],
  ["a document without a stylesheet", SCRIPT],
  ["a document without a module script", STYLESHEET],
  ["a document with two module scripts", SCRIPT + SCRIPT + STYLESHEET],
  [
    "a document with an inline module script",
    '<script type="module">1</script>' + STYLESHEET,
  ],
  [
    "a document with a script outside the board's path",
    SCRIPT.replace("./", "/") + STYLESHEET,
  ],
  [
    "a document with a stylesheet of another origin",
    SCRIPT + STYLESHEET.replace("./", "https://board.check.test/a/"),
  ],
  [
    "a document with a script of the API",
    SCRIPT.replace("./assets", "./api") + STYLESHEET,
  ],
] as const) {
  test(`${name} is no page build`, () => {
    assert.strictEqual(pageBuildIn(html, BASE), null);
  });
}

test("the running page and the host's document name the same page build alike", () => {
  const running = pageBuildOf([BUILD.script], BUILD.stylesheets, BASE + "#s1");
  const host = pageBuildIn(SCRIPT + STYLESHEET, BASE);

  assert.ok(running && host);
  assert.strictEqual(buildName(running), buildName(host));
});

test("another script or another stylesheet is another page build", () => {
  const names = [
    BUILD,
    { ...BUILD, script: BASE + "assets/b.js" },
    { ...BUILD, stylesheets: [BASE + "assets/b.css"] },
  ].map(buildName);

  assert.strictEqual(new Set(names).size, 3);
});

test("no board's caches begin like those of a board below its path", () => {
  assert.ok(!keptPagePrefix("/a/").startsWith(keptPagePrefix("/")));
});

const IN_SIGHT = { hidden: false, unanswered: false, sinceLast: 60000 };

for (const [name, standing, due] of [
  ["a minute after the last comparison", {}, true],
  ["less than a minute after the last comparison", { sinceLast: 59999 }, false],
  ["in a hidden page", { hidden: true }, false],
  ["while a comparison is unanswered", { unanswered: true }, false],
] as const) {
  test(`a comparison is ${due ? "" : "not "}due ${name}`, () => {
    assert.strictEqual(comparisonDue({ ...IN_SIGHT, ...standing }), due);
  });
}

const ANSWER: Unsent = {
  kind: "answer",
  text: "Five weeks",
  itemOpen: true,
  answered: false,
  formOpen: false,
};
const ANSWERED: Unsent = { ...ANSWER, answered: true };
const DRAFT: Unsent = { kind: "draft", text: "Go on", takesMessages: true };
const FAILED: Unsent = {
  kind: "message",
  state: "failed",
  takesMessages: true,
};

for (const [name, unsent, holds] of [
  ["an answer for an open item", ANSWER, true],
  ["an answer for a closed item", { ...ANSWER, itemOpen: false }, false],
  ["a blank answer", { ...ANSWER, text: " \n" }, false],
  [
    "an answer for an answered item whose form is open",
    { ...ANSWERED, formOpen: true },
    true,
  ],
  ["an answer for an answered item whose form is closed", ANSWERED, false],
  [
    "an answer for a closed item whose form was left open",
    { ...ANSWERED, formOpen: true, itemOpen: false },
    false,
  ],
  ["a draft for a session that takes messages", DRAFT, true],
  [
    "a draft for a session that takes none",
    { ...DRAFT, takesMessages: false },
    false,
  ],
  ["a blank draft", { ...DRAFT, text: " \n" }, false],
  ["a failed message", FAILED, true],
  ["an unconfirmed message", { ...FAILED, state: "unconfirmed" }, true],
  ["a message of unknown outcome", { ...FAILED, state: "unknown" }, true],
  [
    "a failed message to a session that takes none",
    { ...FAILED, takesMessages: false },
    false,
  ],
  [
    "an unconfirmed message to a session that takes none",
    { ...FAILED, state: "unconfirmed", takesMessages: false },
    false,
  ],
  [
    "a message of unknown outcome to a session that takes none",
    { ...FAILED, state: "unknown", takesMessages: false },
    false,
  ],
  ["a message being sent", { ...FAILED, state: "sending" }, true],
  [
    "a message being sent to a session that takes none any more",
    { ...FAILED, state: "sending", takesMessages: false },
    true,
  ],
  ["a delivered message", { ...FAILED, state: "delivered" }, false],
  [
    "images for a live Control view",
    { kind: "images", controlLive: true },
    true,
  ],
  [
    "images for a Control view that is not live",
    { kind: "images", controlLive: false },
    false,
  ],
] satisfies [string, Unsent, boolean][]) {
  test(`${name} ${holds ? "holds" : "does not hold"} the reload back`, () => {
    assert.strictEqual(holdsReload(unsent), holds);
  });
}

const FREE: ReloadHolds = {
  hidden: false,
  textUnsent: false,
  startFormOpen: false,
  sheetOpen: false,
  writing: false,
  imageSending: false,
  sinceTerminalKey: null,
};

test("a page in which nothing is under way may reload", () => {
  assert.strictEqual(mayReload(FREE), true);
});

for (const [name, hold] of [
  ["a hidden page", { hidden: true }],
  ["unsent text", { textUnsent: true }],
  ["an open start form", { startFormOpen: true }],
  ["an open sheet", { sheetOpen: true }],
  ["a write without an answer", { writing: true }],
  ["an image being sent", { imageSending: true }],
  ["a key to the terminal just now", { sinceTerminalKey: 0 }],
  ["a key to the terminal before a short pause", { sinceTerminalKey: 9999 }],
] as const) {
  test(`${name} holds the reload back`, () => {
    assert.strictEqual(mayReload({ ...FREE, ...hold }), false);
  });
}

test("a terminal that got no key for ten seconds holds nothing back", () => {
  assert.strictEqual(mayReload({ ...FREE, sinceTerminalKey: 10000 }), true);
});
