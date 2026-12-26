// @ts-nocheck
import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

import "../../src/registered-views.ts";
import { registered } from "../../src/views.ts";
import { VIEW_MODULES } from "./page-files.js";

test("every module of views/ is registered once, the initiative first", () => {
  const names = registered().map((view) => view.name);
  const files = fs.readdirSync(VIEW_MODULES);

  assert.strictEqual(names[0], "initiative");
  assert.deepStrictEqual(
    [...names].sort(),
    files.map((file) => path.parse(file).name).sort(),
  );
});
