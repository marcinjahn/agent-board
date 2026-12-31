/* The page's look comes from the custom properties of styles/tokens.css. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

import { SCRIPTS, STYLES as STYLE_FILES } from "./page-files.js";
import { declarations, ruleOf, withoutComments } from "./style-rules.js";

const TOKENS = "tokens.css";

function read(file) {
  return fs.readFileSync(file, "utf8");
}

const STYLES = fs.readdirSync(STYLE_FILES).map((file) => ({
  file,
  text: withoutComments(read(path.join(STYLE_FILES, file))),
}));

const SCRIPT = SCRIPTS.map(read).join("\n");

function names(text, pattern) {
  return [...text.matchAll(pattern)].map(([, name]) => name);
}

const CORNERS = ["--r", "--r-s", "--r-x", "--r-key", "--r-pill"];
const RADIUS = /^border(-[a-z]+)*-radius$/;

/* A corner is a token, the upper one of a sheet, or that of a chosen part inside a track. */
const CORNER = new RegExp(
  [
    `^var\\((${CORNERS.join("|")})\\)$`,
    "^calc\\(var\\(--r\\) \\* 1\\.4\\)$",
    `^max\\(0px, calc\\(var\\((${CORNERS.join("|")})\\) - 2px\\)\\)$`,
  ].join("|"),
);

/* What is round whatever corners are chosen. */
const ROUND = [
  ".count",
  ".grouped-box",
  ".place-mark",
  ".usage-dot",
  ".message-mark",
];

/* What floats has corners of its own, which are only smaller where the others are square. */
const OWN = {
  ".places-bar, .message-button, .wrap:not([data-keyboard]) .overview-foot[data-floating]":
    "var(--places-radius)",
  ".place-button": "var(--places-mark-radius)",
  ".place-highlight": "var(--places-mark-radius)",
  /* The tint of a row, which has the corners of the row. */
  ".grouped-rows > li[data-arrived]::after": "inherit",
};

/* The parts of one control of two parts, whose corners are square where they meet. */
const JOINED = [
  ".pause-all-buttons > #pause-all-open",
  ".pause-all-buttons > .btn.pause-target-open",
  ".on-rail #pause-all-open",
  ".on-rail .pause-all-buttons > .btn.pause-target-open",
  /* The entries of one list, which the list's own corners bound. */
  ".btn.pause-target-choice",
];

/* Every declaration of a corner outside the tokens, with the selector of its rule. */
function corners() {
  return STYLES.filter(({ file }) => file !== TOKENS).flatMap(
    ({ file, text }) =>
      [...text.matchAll(/([^{};]+)\{([^{}]*)\}/g)].flatMap(
        ([, selector, body]) =>
          declarations(`{${body}}`)
            .filter(({ property }) => RADIUS.test(property))
            .map((declaration) => ({
              file,
              selector: selector.trim().replace(/\s+/g, " "),
              ...declaration,
            })),
      ),
  );
}

test("every corner is one of the tokens, only what is round has the round one, and only what floats has its own", () => {
  const found = corners()
    .filter(
      ({ selector, value }) =>
        !CORNER.test(value) &&
        OWN[selector] !== value &&
        !(value === "var(--radius-round)" && ROUND.includes(selector)) &&
        !(value === "0" && JOINED.includes(selector)),
    )
    .map(
      ({ file, selector, property, value }) =>
        `${file}: ${selector}: ${property}: ${value}`,
    );
  assert.deepStrictEqual(found, []);
});

test("square corners make every corner token zero, and those of the floating bar small", () => {
  const tokens = STYLES.find(({ file }) => file === TOKENS).text;
  assert.deepStrictEqual(ruleOf(tokens, ':root[data-corners="square"]'), [
    ...CORNERS.map((property) => ({ property, value: "0px" })),
    { property: "--places-radius", value: "6px" },
    { property: "--places-mark-radius", value: "2px" },
  ]);
});

test("only the tokens hold colours and type sizes", () => {
  const literal = ({ property, value }) =>
    /#[0-9a-f]{3,8}\b|\b(?:rgb|hsl)a?\(|\b(?:white|black)\b(?!-)/i.test(
      value,
    ) ||
    (property === "font-size" &&
      !/^(inherit|var\(--text-[a-z]+\))$/.test(value)) ||
    (property === "font" && !/^(inherit$|.*var\(--text-[a-z]+\))/.test(value));
  const found = STYLES.filter(({ file }) => file !== TOKENS).flatMap(
    ({ file, text }) =>
      declarations(text)
        .filter(literal)
        .map(({ property, value }) => `${file}: ${property}: ${value}`),
  );
  assert.deepStrictEqual(found, []);
});

test("every custom property that is read is defined", () => {
  const css = STYLES.map(({ text }) => text).join("\n");
  const defined = new Set([
    ...names(css, /(--[a-z0-9-]+)\s*:/g),
    ...names(
      SCRIPT,
      /(?:setProperty|writeProperty)\(\s*(?:[^",()]+(?:\(\))?,\s*)?"(--[a-z0-9-]+)"/g,
    ),
  ]);
  const read = [
    ...names(css, /var\((--[a-z0-9-]+)/g),
    ...names(SCRIPT, /cssValue\("(--[a-z0-9-]+)"\)/g),
  ];
  assert.deepStrictEqual(
    read.filter((name) => !defined.has(name)),
    [],
  );
});

test("the chosen dark theme has the values of the system's dark theme", () => {
  const tokens = STYLES.find(({ file }) => file === TOKENS).text;
  assert.deepStrictEqual(
    ruleOf(tokens, ':root[data-theme="dark"]'),
    ruleOf(tokens, ':root:not([data-theme="light"])'),
  );
});
