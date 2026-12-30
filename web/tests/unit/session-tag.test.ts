import assert from "node:assert";
import { test } from "vitest";

import {
  SESSION_TAGS,
  sessionTag,
  silencedEnding,
  taggedEnding,
  tagName,
} from "../../src/rules/session-tag.ts";
import cases from "../fixtures/session-tags.json";

/* The server reads a session's tag by the same cases. */
test("the words of a tag, in their order", () => {
  assert.deepStrictEqual([...SESSION_TAGS], cases.words);
  for (const word of cases.words) assert.strictEqual(sessionTag(word), word);
});

test("anything else is no tag", () => {
  for (const value of [...cases.none, undefined])
    assert.strictEqual(sessionTag(value), null, JSON.stringify(value));
});

test("a tag's name in the menu, and what it adds to the words of a row", () => {
  assert.deepStrictEqual(SESSION_TAGS.map(tagName), [
    "Sky",
    "Teal",
    "Lime",
    "Pink",
    "Purple",
  ]);
  assert.strictEqual(tagName(null), "None");
  assert.strictEqual(taggedEnding("teal"), ", tagged teal");
  assert.strictEqual(taggedEnding(null), "");
});

test("what silence adds to the words of a row", () => {
  assert.strictEqual(silencedEnding(true), ", silenced");
  assert.strictEqual(silencedEnding(undefined), "");
});
