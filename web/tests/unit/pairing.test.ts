import assert from "node:assert";
import { test } from "vitest";

import {
  codeInFragment,
  codeLife,
  codeTyped,
  suggestedName,
} from "../../src/rules/pairing.ts";

test("only the fragment of a pairing link carries a code", () => {
  assert.strictEqual(codeInFragment("#pair=MADE-UP1"), "MADE-UP1");
  assert.strictEqual(codeInFragment("#pair="), "");
  for (const hash of ["", "#pair", "#a/control", "#deploys/pair=x"])
    assert.strictEqual(codeInFragment(hash), null, hash);
});

test("a code is typed on its own or pasted in its whole link", () => {
  assert.strictEqual(codeTyped("  made-up1 "), "made-up1");
  assert.strictEqual(
    codeTyped(" https://desk.example.test/#pair=MADE-UP1\n"),
    "MADE-UP1",
  );
  assert.strictEqual(codeTyped("   "), "");
});

test("the life of a code is told in whole minutes that it has", () => {
  assert.strictEqual(codeLife(600), "10 minutes");
  assert.strictEqual(codeLife(119), "1 minute");
  assert.strictEqual(codeLife(59), "less than a minute");
});

const IPHONE =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
const MAC =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";

test.each([
  [
    "Firefox on Linux",
    "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0",
    false,
    0,
  ],
  [
    "Chrome on Android",
    "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36",
    false,
    5,
  ],
  [
    "Edge on Windows",
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36 Edg/140.0.0.0",
    false,
    0,
  ],
  ["Safari on iPhone", IPHONE, false, 5],
  ["iPhone Home Screen app", IPHONE, true, 5],
  ["Safari on Mac", MAC, false, 0],
  ["Safari on iPad", MAC, false, 5],
  ["Browser", "", false, 0],
])(
  "a device is suggested the name %s",
  (name, userAgent, standalone, touch) => {
    assert.strictEqual(
      suggestedName({ userAgent, standalone, maxTouchPoints: touch }),
      name,
    );
  },
);
