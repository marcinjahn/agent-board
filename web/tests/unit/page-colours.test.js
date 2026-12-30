/* What the page tells a browser of its colours before any style sheet is there. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

import { MANIFEST, PAGE, STYLES } from "./page-files.js";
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

function ownStyle() {
  const found = [...HTML.matchAll(/<style>([^]*?)<\/style>/g)];
  assert.strictEqual(found.length, 1, "style elements");
  return withoutComments(found[0][1]);
}

test.each([
  ["light", ":root"],
  ["dark by the system", ':root:not([data-theme="light"])'],
  ["dark by choice", ':root[data-theme="dark"]'],
])("the ground before the stylesheet is that of the page, %s", (_, rule) => {
  const ground = ruleOf(ownStyle(), rule).find(
    ({ property }) => property === "background-color",
  )?.value;

  assert.ok(ground);
  assert.strictEqual(ground, pageColour(rule));
});

test("the ground follows the system's dark scheme only where light is not chosen", () => {
  assert.match(
    ownStyle(),
    /@media \(prefers-color-scheme: dark\) \{\s*:root:not\(\[data-theme="light"\]\) \{/,
  );
});

test("the ground before the stylesheet lies in a layer, below what the stylesheet says", () => {
  const base = withoutComments(
    fs.readFileSync(path.join(STYLES, "base.css"), "utf8"),
  );
  const canvas = ruleOf(base, "html").find(
    ({ property }) => property === "background",
  )?.value;

  assert.match(ownStyle().trim(), /^@layer ground \{[^]*\}$/);
  assert.strictEqual(canvas, "var(--bg)");
});

test("the installed app's colours are those of the dark page", () => {
  const manifest = JSON.parse(fs.readFileSync(MANIFEST, "utf8"));
  const dark = pageColour(':root[data-theme="dark"]');

  assert.strictEqual(manifest.theme_color, dark);
  assert.strictEqual(manifest.background_color, dark);
});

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
