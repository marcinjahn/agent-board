/* The symbols that the fonts of the page have for the terminal. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

import { STYLES } from "./page-files.js";
import { declarations, ruleOf, withoutComments } from "./style-rules.js";

const PUBLIC = path.join(import.meta.dirname, "..", "..", "public");

/* The icons that programs draw, by the first and last code point of each run. */
const KEPT = {
  "Nerd Fonts 3": [
    [0x23fb, 0x23fe],
    [0x2b58, 0x2b58],
    [0xe000, 0xe00a],
    [0xe0a0, 0xe0a3],
    [0xe0b0, 0xe0c8],
    [0xe0ca, 0xe0ca],
    [0xe0cc, 0xe0d2],
    [0xe0d4, 0xe0d4],
    [0xe0d6, 0xe0d7],
    [0xe200, 0xe2a9],
    [0xe300, 0xe3e3],
    [0xe5fa, 0xe6bb],
    [0xe700, 0xe958],
    [0xea60, 0xea88],
    [0xea8a, 0xea8c],
    [0xea8f, 0xeac7],
    [0xeac9, 0xeac9],
    [0xeacc, 0xeb09],
    [0xeb0b, 0xeb4e],
    [0xeb50, 0xec5e],
    [0xec60, 0xec84],
    [0xed00, 0xefcf],
    [0xf000, 0xf385],
    [0xf400, 0xf533],
    [0xf0001, 0xf1af0],
  ],
  "Nerd Fonts 2": [[0xf534, 0xf8ff]],
  "the padlocks of both": [
    [0xf023, 0xf023],
    [0xf09c, 0xf09c],
    [0xf13e, 0xf13e],
    [0xf83d, 0xf840],
    [0xf033e, 0xf0341],
    [0xf0fc6, 0xf0fc6],
  ],
};

function read(file) {
  return withoutComments(fs.readFileSync(path.join(STYLES, file), "utf8"));
}

/* The code points that a TrueType font has a glyph for, from the formats 4 and 12 of its `cmap`
   table. */
function codePointsOf(file) {
  const font = fs.readFileSync(file);
  const records = Array.from(
    { length: font.readUInt16BE(4) },
    (_, index) => 12 + 16 * index,
  );
  const record = records.find(
    (at) => font.toString("latin1", at, at + 4) === "cmap",
  );
  const cmap = font.readUInt32BE(record + 8);
  const found = new Set();
  for (let index = 0; index < font.readUInt16BE(cmap + 2); index++) {
    const table = cmap + font.readUInt32BE(cmap + 8 + 8 * index);
    const format = font.readUInt16BE(table);
    if (format === 12) addGroups(font, table, found);
    if (format === 4) addSegments(font, table, found);
  }
  return found;
}

function addGroups(font, table, found) {
  for (let index = 0; index < font.readUInt32BE(table + 12); index++) {
    const group = table + 16 + 12 * index;
    const first = font.readUInt32BE(group);
    const last = font.readUInt32BE(group + 4);
    const glyph = font.readUInt32BE(group + 8);
    for (let code = first; code <= last; code++)
      if (glyph + code - first > 0) found.add(code);
  }
}

function addSegments(font, table, found) {
  const size = font.readUInt16BE(table + 6);
  for (let segment = 0; segment < size; segment += 2) {
    const ends = table + 14 + segment;
    const starts = ends + size + 2;
    const deltas = starts + size;
    const offsets = deltas + size;
    const first = font.readUInt16BE(starts);
    const delta = font.readUInt16BE(deltas);
    const offset = font.readUInt16BE(offsets);
    for (let code = first; code <= font.readUInt16BE(ends); code++) {
      const listed = offset
        ? font.readUInt16BE(offsets + offset + 2 * (code - first))
        : code;
      if (listed && (listed + delta) & 0xffff) found.add(code);
    }
  }
}

/* The fonts of the terminal's stack that come with the page, and the code points that the browser
   asks each of them for. */
function terminalFonts() {
  const tokens = declarations(read("tokens.css"));
  const stack = tokens.find(({ property }) => property === "--terminal-font");
  const faces = read("base.css")
    .split("@font-face")
    .slice(1)
    .map((text) => {
      const face = Object.fromEntries(
        ruleOf(`@font-face${text}`, "@font-face").map(({ property, value }) => [
          property,
          value,
        ]),
      );
      return {
        family: face["font-family"],
        glyphs: codePointsOf(
          path.join(PUBLIC, face.src.match(/url\("\/([^"]+)"\)/)[1]),
        ),
        ranges: face["unicode-range"].split(",").map((range) => {
          const [first, last = first] = range.trim().slice(2).split("-");
          return [first, last].map((digits) => parseInt(digits, 16));
        }),
      };
    });
  return faces.filter(({ family }) =>
    stack.value.split(/,\s*/).includes(family),
  );
}

test("the terminal's fonts have a glyph for every icon of Nerd Fonts 2 and 3 that is kept", () => {
  const fonts = terminalFonts();
  const drawn = (code) =>
    fonts.some(
      ({ glyphs, ranges }) =>
        glyphs.has(code) &&
        ranges.some(([first, last]) => first <= code && code <= last),
    );
  for (const [name, runs] of Object.entries(KEPT)) {
    const missing = runs
      .flatMap(([first, last]) =>
        Array.from({ length: last - first + 1 }, (_, index) => first + index),
      )
      .filter((code) => !drawn(code))
      .map((code) => `U+${code.toString(16).toUpperCase()}`);
    assert.deepStrictEqual(missing, [], name);
  }
});
