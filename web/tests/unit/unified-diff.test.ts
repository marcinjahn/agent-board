import assert from "node:assert";
import { test } from "vitest";

import { diffLines, gutters } from "../../src/rules/unified-diff.ts";

const diff = (...lines: string[]) => lines.join("\n") + "\n";

/* The lines as kind, both numbers and text. */
const read = (text: string) =>
  diffLines(text).map(({ kind, before, after, text: line }) => [
    kind,
    before,
    after,
    line,
  ]);

test("an added file has only lines after", () => {
  const text = diff(
    "diff --git a/notes.txt b/notes.txt",
    "new file mode 100644",
    "index 0000000..8dfd32c",
    "--- /dev/null",
    "+++ b/notes.txt",
    "@@ -0,0 +1,2 @@",
    "+numbat",
    "+quokka",
  );
  assert.deepStrictEqual(read(text), [
    ["hunk", null, null, "@@ -0,0 +1,2 @@"],
    ["added", null, 1, "numbat"],
    ["added", null, 2, "quokka"],
  ]);
});

test("a deleted file has only lines before", () => {
  const text = diff(
    "diff --git a/notes.txt b/notes.txt",
    "deleted file mode 100644",
    "--- a/notes.txt",
    "+++ /dev/null",
    "@@ -1 +0,0 @@",
    "-numbat",
  );
  assert.deepStrictEqual(read(text), [
    ["hunk", null, null, "@@ -1 +0,0 @@"],
    ["removed", 1, null, "numbat"],
  ]);
});

test("a renamed file has the lines that changed, or none", () => {
  const header = [
    "diff --git a/old.txt b/new.txt",
    "similarity index 90%",
    "rename from old.txt",
    "rename to new.txt",
  ];
  assert.deepStrictEqual(read(diff(...header)), []);
  const text = diff(
    ...header,
    "--- a/old.txt",
    "+++ b/new.txt",
    "@@ -4,2 +4,2 @@ fn wombat()",
    " numbat",
    "-quokka",
    "+bilby",
  );
  assert.deepStrictEqual(read(text), [
    ["hunk", null, null, "@@ -4,2 +4,2 @@ fn wombat()"],
    ["context", 4, 4, "numbat"],
    ["removed", 5, null, "quokka"],
    ["added", null, 5, "bilby"],
  ]);
});

test("each hunk counts from its own numbers", () => {
  const text = diff(
    "@@ -1,2 +1,3 @@",
    " numbat",
    "+quokka",
    " bilby",
    "@@ -40,2 +41 @@",
    "-wombat",
    " possum",
  );
  assert.deepStrictEqual(read(text), [
    ["hunk", null, null, "@@ -1,2 +1,3 @@"],
    ["context", 1, 1, "numbat"],
    ["added", null, 2, "quokka"],
    ["context", 2, 3, "bilby"],
    ["hunk", null, null, "@@ -40,2 +41 @@"],
    ["removed", 40, null, "wombat"],
    ["context", 41, 41, "possum"],
  ]);
});

test("a missing last newline is a note on either side", () => {
  const text = diff(
    "@@ -1 +1 @@",
    "-numbat",
    "\\ No newline at end of file",
    "+quokka",
    "\\ No newline at end of file",
  );
  const note = ["note", null, null, "No newline at end of file"];
  assert.deepStrictEqual(read(text), [
    ["hunk", null, null, "@@ -1 +1 @@"],
    ["removed", 1, null, "numbat"],
    note,
    ["added", null, 1, "quokka"],
    note,
  ]);
});

test("a line of the file that looks like a header is a line of the file", () => {
  const text = diff(
    "@@ -1,3 +1,3 @@",
    "--- a/query.sql",
    "+++ b/query.sql",
    " diff --git a/x b/x",
    "-@@ -1 +1 @@",
    "+@@ -2 +2 @@",
  );
  assert.deepStrictEqual(read(text), [
    ["hunk", null, null, "@@ -1,3 +1,3 @@"],
    ["removed", 1, null, "-- a/query.sql"],
    ["added", null, 1, "++ b/query.sql"],
    ["context", 2, 2, "diff --git a/x b/x"],
    ["removed", 3, null, "@@ -1 +1 @@"],
    ["added", null, 3, "@@ -2 +2 @@"],
  ]);
});

test("a changed mode is a note", () => {
  const text = diff(
    "diff --git a/run b/run",
    "old mode 100644",
    "new mode 100755",
  );
  assert.deepStrictEqual(read(text), [
    ["note", null, null, "old mode 100644"],
    ["note", null, null, "new mode 100755"],
  ]);
});

test("an empty line of the file stays, also where its space got lost", () => {
  const text = diff("@@ -1,3 +1,3 @@", " ", "", "-numbat", "+");
  assert.deepStrictEqual(read(text), [
    ["hunk", null, null, "@@ -1,3 +1,3 @@"],
    ["context", 1, 1, ""],
    ["context", 2, 2, ""],
    ["removed", 3, null, "numbat"],
    ["added", null, 3, ""],
  ]);
});

test("what is not understood is a plain line", () => {
  assert.deepStrictEqual(read(""), []);
  assert.deepStrictEqual(read("numbat\n+quokka\n@@ what @@"), [
    ["plain", null, null, "numbat"],
    ["plain", null, null, "+quokka"],
    ["plain", null, null, "@@ what @@"],
  ]);
  assert.deepStrictEqual(read("@@ -1 +1 @@\n?numbat\n-quokka\n"), [
    ["hunk", null, null, "@@ -1 +1 @@"],
    ["plain", null, null, "?numbat"],
    ["plain", null, null, "-quokka"],
  ]);
  assert.deepStrictEqual(read("@@ -1 +1 @@\n-a\n+b\n+one too many\n"), [
    ["hunk", null, null, "@@ -1 +1 @@"],
    ["removed", 1, null, "a"],
    ["added", null, 1, "b"],
    ["plain", null, null, "+one too many"],
  ]);
});

test("the gutters have both numbers and the sign, all equally wide", () => {
  const text = diff("@@ -9,2 +9,2 @@", " numbat", "-quokka", "+bilby");
  assert.deepStrictEqual(gutters(diffLines(text)), [
    "       ",
    " 9  9  ",
    "10    −",
    "   10 +",
  ]);
  assert.deepStrictEqual(gutters([]), []);
});
