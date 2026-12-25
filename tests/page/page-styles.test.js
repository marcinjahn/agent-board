"use strict";

/* The page's look comes from the custom properties of styles/tokens.css. */

const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.join(__dirname, "..", "..");
const TOKENS = "tokens.css";

function read(file) {
  return fs.readFileSync(path.join(ROOT, file), "utf8");
}

function withoutComments(text) {
  return text.replace(/\/\*[^]*?\*\//g, "");
}

const STYLES = fs.readdirSync(path.join(ROOT, "styles")).map((file) => ({
  file,
  text: withoutComments(read(`styles/${file}`)),
}));

const SCRIPT = read("board.js");

/* Every `property: value` of a style sheet. */
function declarations(text) {
  return [
    ...text.matchAll(/(?<=[{;]\s*)([a-z0-9-]+)\s*:\s*([^;{}]+)(?=[;}])/g),
  ].map(([, property, value]) => ({ property, value: value.trim() }));
}

function names(text, pattern) {
  return [...text.matchAll(pattern)].map(([, name]) => name);
}

test("only the tokens hold colours, corners and type sizes", () => {
  const literal = ({ property, value }) =>
    /#[0-9a-f]{3,8}\b|\b(?:rgb|hsl)a?\(|\b(?:white|black)\b(?!-)/i.test(
      value,
    ) ||
    (/^border(-[a-z]+)*-radius$/.test(property) &&
      !/^var\(--radius(-round)?\)$/.test(value)) ||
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
  const block = (selector) => {
    const start = tokens.indexOf(`${selector} {`);
    assert.ok(start >= 0, `${TOKENS} has no rule ${selector}`);
    return declarations(tokens.slice(start, tokens.indexOf("}", start) + 1));
  };
  assert.deepStrictEqual(
    block(':root[data-theme="dark"]'),
    block(':root:not([data-theme="light"])'),
  );
});
