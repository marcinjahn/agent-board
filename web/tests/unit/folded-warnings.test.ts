import assert from "node:assert";
import { test } from "vitest";

import { foldedLine } from "../../src/rules/board-warnings.ts";

test("the folded warnings say the first one and how many more there are", () => {
  assert.strictEqual(foldedLine([]), null);
  assert.deepStrictEqual(foldedLine(["First."]), { first: "First.", more: "" });
  assert.deepStrictEqual(foldedLine(["First.", "Second."]), {
    first: "First.",
    more: "and 1 more",
  });
  assert.deepStrictEqual(foldedLine(["First.", "Second.", "Third."]), {
    first: "First.",
    more: "and 2 more",
  });
});
