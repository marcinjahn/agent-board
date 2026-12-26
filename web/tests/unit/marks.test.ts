import assert from "node:assert";
import { test } from "vitest";

import { countAttributes, markAttributes, noticeClass } from "../../src/marks.ts";

const WAITING = { shape: "count", tone: "warn", label: "Waiting for you", count: 2 } as const;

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

test("a count names the state only where it stands for it without words beside it", () => {
  const said = (isMark: boolean, worded: boolean) => {
    const attributes = countAttributes(WAITING, isMark, worded);
    return [attributes.class, attributes.title, attributes["aria-label"]];
  };
  assert.deepStrictEqual(said(true, false), [
    "count count-mark",
    "Waiting for you",
    "Waiting for you, 2 need you",
  ]);
  assert.deepStrictEqual(said(true, true), ["count count-mark", "Needs you", "2 need you"]);
  assert.deepStrictEqual(said(false, false), ["count", "Needs you", "2 need you"]);
});

test("only a bad notice has a class of its own", () => {
  assert.strictEqual(noticeClass("bad"), "note bad");
  assert.strictEqual(noticeClass("warn"), "note");
});
