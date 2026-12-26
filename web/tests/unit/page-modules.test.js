/* The page is TypeScript modules, which reach one another by their imports only. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { describe, test } from "vitest";

import { SOURCES } from "./page-files.js";
import { oldKinds } from "./page-modules.js";

test("no source of the page is of the old kind", () => {
  const sources = fs
    .readdirSync(SOURCES, { recursive: true })
    .filter((file) => /\.[cm]?[jt]sx?$/.test(file))
    .map((file) => ({
      file,
      text: fs.readFileSync(path.join(SOURCES, file), "utf8"),
    }));
  assert.ok(sources.length > 0);
  assert.deepStrictEqual(oldKinds(sources), []);
});

describe("the old kind is found", () => {
  const faultsOf = (text, file = "module.ts") => oldKinds([{ file, text }]);

  test.each(["old.js", "rules/old.mjs", "components/old.jsx"])(
    "in the untyped script %s",
    (file) => {
      assert.deepStrictEqual(faultsOf("export {};", file), [
        `${file} is not TypeScript`,
      ]);
    },
  );

  test.each([
    ["on the window", `window.ItemRules = { found };`],
    ["on the global object", `globalThis.ItemRules = { found };`],
    ["on itself", `self.ItemRules = { found };`],
    ["by a name in brackets", `window["ItemRules"] = found;`],
    ["where there is none yet", `window.ItemRules ||= {};`],
    ["past the compiler", `(window as unknown as Record<string, unknown>).found = found;`],
    ["by assigning its members", `Object.assign(window, { found });`],
    ["by defining it", `Object.defineProperty(globalThis, "found", { value: found });`],
  ])("in a module that puts something %s", (_, text) => {
    assert.deepStrictEqual(faultsOf(text), [
      "module.ts puts something on the global object",
    ]);
  });

  test.each([
    ["a global", `export {}; declare global { var found: boolean; }`],
    ["a member of the window", `interface Window { found: boolean }`],
  ])("in a module that declares %s", (_, text) => {
    assert.deepStrictEqual(faultsOf(text), ["module.ts declares a global"]);
  });

  test("but not where a module only uses the window or names its own self", () => {
    assert.deepStrictEqual(
      faultsOf(`
        window.addEventListener("online", wake);
        document.title = window.name;
        function hold() { var self = this; self.timer = null; }
      `),
      [],
    );
  });
});
