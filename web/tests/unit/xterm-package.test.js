/* A version of xterm.js is taken only on purpose, after touch scrolling, the kitty keyboard
   protocol and the picture of a session joined late were checked in it. */

import assert from "node:assert";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

const PACKAGE = path.join(
  import.meta.dirname,
  "..",
  "..",
  "node_modules",
  "@xterm",
  "xterm",
);

const CHECKSUMS = {
  "lib/xterm.js":
    "be452111f963ec0995d7363ddb4f90dddf9cf1ac23a1ee8c1a8080a1acb84c58",
  "css/xterm.css":
    "4d9a1d50808997f097ccc6040a5da6f6cb06b14e5ee2402df5196a218bba838f",
};

for (const [file, checksum] of Object.entries(CHECKSUMS)) {
  test(`${file} of xterm.js is the file that was checked`, () => {
    const content = fs.readFileSync(path.join(PACKAGE, file));
    assert.strictEqual(
      createHash("sha256").update(content).digest("hex"),
      checksum,
    );
  });
}
