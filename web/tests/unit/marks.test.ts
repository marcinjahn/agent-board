import assert from "node:assert";
import { test } from "vitest";

import { countAttributes, markAttributes, needsWords, noticeClass } from "../../src/marks.ts";

const WAITING = { shape: "count", tone: "warn", label: "Waiting for you" } as const;

test("a mark is named to a screen reader unless words beside it say the state", () => {
  assert.deepStrictEqual(markAttributes(WAITING), {
    class: "mark mark-count warn",
    role: "img",
    title: "Waiting for you",
    "aria-label": "Waiting for you",
    "aria-hidden": undefined,
  });
  assert.deepStrictEqual(markAttributes(WAITING, true), {
    class: "mark mark-count warn",
    role: undefined,
    title: "Waiting for you",
    "aria-label": undefined,
    "aria-hidden": "true",
  });
});

test("a count names the state only where no words beside it say that", () => {
  assert.deepStrictEqual(countAttributes(2), {
    class: "count count-mark",
    role: "img",
    title: "Needs you",
    "aria-label": "2 need you",
  });
  assert.deepStrictEqual(countAttributes(2, "Waiting for you"), {
    class: "count count-mark",
    role: "img",
    title: "Waiting for you",
    "aria-label": "Waiting for you, 2 need you",
  });
});

test("the words beside a count are the state's own only while the session waits for the user", () => {
  assert.strictEqual(needsWords({ state: "waiting", label: "Waiting for you" }), "Waiting for you");
  assert.strictEqual(needsWords({ state: "working", label: "Claude is working" }), "Needs you");
});

test("only a bad notice has a class of its own", () => {
  assert.strictEqual(noticeClass("bad"), "note bad");
  assert.strictEqual(noticeClass("warn"), "note");
});
