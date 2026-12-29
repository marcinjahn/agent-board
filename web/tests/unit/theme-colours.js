/* The colours of the page's tokens in every theme, and the contrast between two of them. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";

import { STYLES } from "./page-files.js";
import { ruleOf, withoutComments } from "./style-rules.js";

const TOKENS = withoutComments(
  fs.readFileSync(path.join(STYLES, "tokens.css"), "utf8"),
);

export const LIGHT = tokensOf(":root");
export const THEMES = {
  light: LIGHT,
  "dark by the system": {
    ...LIGHT,
    ...tokensOf(':root:not([data-theme="light"])'),
  },
  "dark by choice": { ...LIGHT, ...tokensOf(':root[data-theme="dark"]') },
};

function tokensOf(selector) {
  return Object.fromEntries(
    ruleOf(TOKENS, selector).map(({ property, value }) => [
      property.replace(/^--/, ""),
      value,
    ]),
  );
}

/* The colour as red, green, blue and how much it covers, or null where the value is no colour. */
export function colourOf(theme, token) {
  const value = theme[token];
  const other = value?.match(/^var\(--([\w-]+)\)$/);
  if (other) return colourOf(theme, other[1]);
  const hex = value?.match(/^#([\da-f]{2})([\da-f]{2})([\da-f]{2})$/i);
  if (hex) return [...hex.slice(1).map((part) => parseInt(part, 16)), 1];
  const rgb = value?.match(/^rgb\((\d+) (\d+) (\d+) \/ ([\d.]+)\)$/);
  return rgb ? rgb.slice(1).map(Number) : null;
}

/* Red, green and blue from 0 to 1, in proportion to the light they give. */
export function linearOf(colour) {
  return colour.slice(0, 3).map((part) => {
    const share = part / 255;
    return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
  });
}

function laidOver(top, below) {
  const share = top[3];
  return below.map((part, index) =>
    index === 3 ? 1 : top[index] * share + part * (1 - share),
  );
}

function luminance(colour) {
  const [red, green, blue] = linearOf(colour);
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

/* The contrast of an ink to a ground. A translucent ground names what it lies `over`. */
export function contrast(theme, ink, { token, over }) {
  const own = colourOf(theme, token);
  const ground = over ? laidOver(own, colourOf(theme, over)) : own;
  assert.strictEqual(ground[3], 1, `--${token} names what it lies over`);
  const [darker, lighter] = [colourOf(theme, ink), ground]
    .map(luminance)
    .sort((one, other) => one - other);
  return (lighter + 0.05) / (darker + 0.05);
}
