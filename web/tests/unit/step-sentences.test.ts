import assert from "node:assert";
import { test } from "vitest";

import {
  isUnderWay,
  sentenceParts,
  waitsForUser,
} from "../../src/rules/step-sentences.ts";

test("a sentence asks the user where it waits and opens with that", () => {
  const text = "waits for you: a permission in the terminal";
  assert.ok(waitsForUser({ text, mark: "waiting" }));
  assert.ok(waitsForUser({ text: "waits for you", mark: "waiting" }));
  assert.ok(!waitsForUser({ text, mark: "open" }));
  assert.ok(!waitsForUser({ text: "waits for yours", mark: "waiting" }));
  assert.ok(
    !waitsForUser({
      text: "working: Say who waits for you",
      mark: "waiting",
    }),
  );
});

test("work is under way where it runs, where a check does, or where the user's part is done", () => {
  for (const [text, mark, expected] of [
    ["working: Check It", "running", true],
    ["waits for CI: running", "waiting", true],
    ["you did Task 13, but the session has not recorded it", "waiting", true],
    ["waiting for Phase 4", "waiting", false],
    ["not started", "open", false],
  ] as const)
    assert.strictEqual(isUnderWay({ text, mark }), expected, text);
});

test("a sentence is parted into its state, what is cut and its minutes", () => {
  for (const [start, middle, end] of [
    ["working: ", "Documents · Run the page's unit tests", " · 6\u00a0min"],
    ["last: ", "Run the page's unit tests", ""],
    ["nothing heard for 14\u00a0min · ", "Documents", ""],
    ["nothing heard for 14\u00a0min · ", "2 tasks", ""],
    ["", "nothing heard for", " 14\u00a0min"],
    ["its session is idle · ", "Documents, and 1 more", ""],
    ["its session has ended · ", "Documents", ""],
    ["", "its agent has reported, not recorded yet", " · 3\u00a0min"],
    ["waits for you: ", "a permission in the terminal", ""],
  ])
    assert.deepStrictEqual(sentenceParts(start + middle + end), {
      start,
      middle,
      end,
    });
});

test("a sentence without a known state or minutes stays whole", () => {
  for (const text of [
    "",
    "not started",
    "waiting for Phase 4 and 5 to be merged",
    "marked done, but Task 1 is not",
    "later: words of a newer server",
    "takes 6\u00a0min or more",
    "its session is idle",
    "nothing has worked on this since 14:05 · Documents",
  ])
    assert.deepStrictEqual(sentenceParts(text), {
      start: "",
      middle: text,
      end: "",
    });
});
