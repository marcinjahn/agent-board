/* What the page tells a browser of its colours before any style sheet is there. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

import { PAGE, STYLES } from "./page-files.js";
import { ruleOf, withoutComments } from "./style-rules.js";

const HTML = fs.readFileSync(PAGE, "utf8");
const TOKENS = withoutComments(
  fs.readFileSync(path.join(STYLES, "tokens.css"), "utf8"),
);

function contentOf(name, media) {
  const attributes = [`name="${name}"`, media && `media="${media}"`];
  const found = [...HTML.matchAll(/<meta\b[^>]*>/g)]
    .map(([tag]) => tag)
    .filter((tag) => attributes.every((one) => !one || tag.includes(one)));
  assert.strictEqual(found.length, 1, attributes.join(" "));
  return found[0].match(/\scontent="([^"]*)"/)?.[1];
}

function pageColour(selector) {
  return ruleOf(TOKENS, selector).find(({ property }) => property === "--page")
    ?.value;
}

test("the page takes both colour schemes", () => {
  assert.strictEqual(contentOf("color-scheme"), "light dark");
});

test.each([
  ["light", ":root"],
  ["dark", ':root:not([data-theme="light"])'],
])("the theme colour of the %s scheme is that of the page", (scheme, rule) => {
  const colour = pageColour(rule);

  assert.ok(colour);
  assert.strictEqual(
    contentOf("theme-color", `(prefers-color-scheme: ${scheme})`),
    colour,
  );
});
