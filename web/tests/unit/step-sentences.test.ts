import assert from "node:assert";
import { test } from "vitest";

import { isUnderWay, waitsForUser } from "../../src/rules/step-sentences.ts";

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
