"use strict";

/* The document of custom views is the only definition of the view contract, so it names every
   member of a view module that the frame or the page reads. */

const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.join(__dirname, "..", "..");
const READERS = ["views.js", "board.html"];
const MODULES = path.join(ROOT, "views");

function read(...at) {
  return fs.readFileSync(path.join(ROOT, ...at), "utf8");
}

/* Both readers call a view module `view`; the members that views.js requires are read by a
   computed name, and every shipped module has them. */
function members() {
  const found = new Set();
  for (const file of READERS) {
    for (const [, member] of read(file).matchAll(
      /\bview\.((?:detail\.)?\w+)/g,
    )) {
      found.add(member);
    }
  }
  for (const file of fs.readdirSync(MODULES)) {
    Object.keys(require(path.join(MODULES, file))).forEach((member) =>
      found.add(member),
    );
  }
  return [...found].sort();
}

test("every member of a view module is in the table of the document", () => {
  const document = read("docs", "custom-views.md");
  const found = members();
  assert.ok(found.includes("detail.stamp"), "the readers were not understood");

  const missing = found.filter((member) => {
    const row = new RegExp(`^\\| \`${member.replace(".", "\\.")}[\`(.]`, "m");
    return !row.test(document);
  });
  assert.deepStrictEqual(missing, []);
});
