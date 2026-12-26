/* The document of custom views is the only definition of the view contract, so it names every
   member of a view module that the frame or the page reads. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

import {
  VIEW_MODULES,
  VIEW_READERS,
  VIEWS_DOCUMENT,
  VIEWS_SCRIPT,
} from "./page-files.js";

const READERS = [VIEWS_SCRIPT, ...VIEW_READERS];

function read(file) {
  return fs.readFileSync(file, "utf8");
}

/* The readers call a view module `view`, unlike the store's signal of that name; the members that
   views.ts requires are read by a computed name, and every shipped module has them. */
async function members() {
  const found = new Set();
  for (const file of READERS) {
    for (const [, member] of read(file).matchAll(
      /(?<!\bSelectionStore\.)\bview\.((?:detail\.)?\w+)/g,
    )) {
      found.add(member);
    }
  }
  for (const file of fs.readdirSync(VIEW_MODULES)) {
    const { default: module } = await import(path.join(VIEW_MODULES, file));
    Object.keys(module).forEach((member) => found.add(member));
  }
  return [...found].sort();
}

test("every member of a view module is in the table of the document", async () => {
  const document = read(VIEWS_DOCUMENT);
  const found = await members();
  assert.ok(found.includes("detail.stamp"), "the readers were not understood");

  const missing = found.filter((member) => {
    const row = new RegExp(`^\\| \`${member.replace(".", "\\.")}[\`(.]`, "m");
    return !row.test(document);
  });
  assert.deepStrictEqual(missing, []);
});
