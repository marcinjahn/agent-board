import assert from "node:assert";
import { test } from "vitest";

import { CUT_ORDER } from "../../src/rules/top-bar.ts";

test("the name is cut before the figure, and the state never", () => {
  assert.deepStrictEqual(CUT_ORDER, ["name", "figure"]);
});
