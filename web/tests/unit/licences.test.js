import assert from "node:assert";
import { test } from "vitest";

import {
  allowedLicences,
  isAllowed,
  runtimePackages,
} from "../../build/licences.mjs";

const ALLOWED = ["MIT", "ISC", "Apache-2.0 WITH LLVM-exception"];

test("the allow list is the one of the licenses table", () => {
  const denyToml = `
[bans]
allow = ["left-pad"]

[licenses]
version = 2
allow = [
    "MIT",
    # "GPL-3.0-only",
    "Apache-2.0 WITH LLVM-exception",
]

[licenses.private]
ignore = true
`;
  assert.deepStrictEqual(allowedLicences(denyToml), [
    "MIT",
    "Apache-2.0 WITH LLVM-exception",
  ]);
});

test("a deny.toml without an allow list is an error, not an empty list", () => {
  for (const denyToml of [
    "",
    "[licenses]\nversion = 2\n",
    '[licenses]\nallow = []\n[bans]\nallow = ["MIT"]\n',
  ])
    assert.throws(() => allowedLicences(denyToml), /no list of allowed/);
});

test("an expression passes when allowed licences alone can meet it", () => {
  for (const [expression, expected] of [
    ["MIT", true],
    ["GPL-3.0-only", false],
    ["MIT OR GPL-3.0-only", true],
    ["(GPL-3.0-only OR MIT)", true],
    ["GPL-2.0-only OR GPL-3.0-only", false],
    ["MIT AND ISC", true],
    ["MIT AND GPL-3.0-only", false],
    ["MIT OR ISC AND GPL-3.0-only", true],
    ["(MIT OR ISC) AND GPL-3.0-only", false],
    ["Apache-2.0 WITH LLVM-exception", true],
    ["Apache-2.0", false],
    ["MIT WITH LLVM-exception", false],
    ["", false],
    ["(MIT", false],
    ["MIT ISC", false],
    ["MIT OR", false],
    ["SEE LICENSE IN LICENSE", false],
  ])
    assert.strictEqual(isAllowed(expression, ALLOWED), expected, expression);
});

test("every package that is not for development only is judged", () => {
  const lockfile = {
    packages: {
      "": { name: "page", license: "GPL-3.0-only" },
      "node_modules/plain": { version: "1.0.0", license: "MIT" },
      "node_modules/tool": {
        version: "1.0.0",
        dev: true,
        license: "GPL-3.0-only",
      },
      "node_modules/extra": {
        version: "2.0.0",
        optional: true,
        license: "GPL-3.0-only",
      },
      "node_modules/shared": {
        version: "3.0.0",
        devOptional: true,
        license: "ISC",
      },
      "node_modules/plain/node_modules/@scope/inner": { version: "4.0.0" },
    },
  };
  assert.deepStrictEqual(runtimePackages(lockfile, ALLOWED), [
    {
      location: "node_modules/plain",
      name: "plain",
      version: "1.0.0",
      licence: "MIT",
      allowed: true,
    },
    {
      location: "node_modules/extra",
      name: "extra",
      version: "2.0.0",
      licence: "GPL-3.0-only",
      allowed: false,
    },
    {
      location: "node_modules/shared",
      name: "shared",
      version: "3.0.0",
      licence: "ISC",
      allowed: true,
    },
    {
      location: "node_modules/plain/node_modules/@scope/inner",
      name: "@scope/inner",
      version: "4.0.0",
      licence: undefined,
      allowed: false,
    },
  ]);
});
