import assert from "node:assert";
import { test } from "vitest";

import {
  countAttributes,
  countWords,
  markAttributes,
  noticeClass,
  placeCountAttributes,
} from "../../src/marks.ts";
import type { Counted } from "../../src/marks.ts";

const WAITING = {
  shape: "count",
  tone: "warn",
  label: "Waiting for you",
} as const;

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

const WORKING_STATE = { state: "working", label: "Claude is working" } as const;
const WAITING_STATE = { state: "waiting", label: "Waiting for you" } as const;

/* Each kind of count, with the words beside it, its tooltip and its label. */
const COUNTS: {
  counted: Counted;
  words: ReturnType<typeof countWords>;
  title: string;
  label: string;
}[] = [
  {
    counted: { ...WORKING_STATE, count: 2, toRead: 0 },
    words: { lead: "Needs you", toRead: "" },
    title: "Needs you",
    label: "2 need you",
  },
  {
    counted: { ...WAITING_STATE, count: 2, toRead: 0 },
    words: { lead: "Waiting for you", toRead: "" },
    title: "Waiting for you",
    label: "2 need you",
  },
  {
    counted: { ...WORKING_STATE, count: 2, toRead: 2 },
    words: { lead: "To read", toRead: "" },
    title: "To read",
    label: "2 to read",
  },
  {
    counted: { ...WORKING_STATE, count: 3, toRead: 2 },
    words: { lead: "Needs you", toRead: "2 to read" },
    title: "Needs you · 2 to read",
    label: "3 in all: 1 needs you, 2 to read",
  },
  {
    counted: { ...WAITING_STATE, count: 3, toRead: 2 },
    words: { lead: "Waiting for you", toRead: "2 to read" },
    title: "Waiting for you · 2 to read",
    label: "3 in all: 1 needs you, 2 to read",
  },
];

test("the words, tooltip and label of a count tell deciding from reading", () => {
  for (const { counted, words, title, label } of COUNTS) {
    const name = `${counted.state}, ${label}`;
    assert.deepStrictEqual(countWords(counted), words, name);
    for (const attributes of [
      countAttributes(counted),
      placeCountAttributes(counted),
    ]) {
      assert.strictEqual(attributes.title, title, name);
      assert.strictEqual(attributes["aria-label"], label, name);
    }
  }
});

test("a count that stands alone names the state in front only while the session waits", () => {
  const labels = COUNTS.map(
    ({ counted }) => countAttributes(counted, true)["aria-label"],
  );
  assert.deepStrictEqual(labels, [
    "2 need you",
    "Waiting for you, 2 need you",
    "2 to read",
    "3 in all: 1 needs you, 2 to read",
    "Waiting for you, 3 in all: 1 needs you, 2 to read",
  ]);
});

test("a count of items without a session's state says that they need the user", () => {
  assert.deepStrictEqual(countAttributes({ count: 2, toRead: 0 }), {
    class: "count count-mark",
    role: "img",
    title: "Needs you",
    "aria-label": "2 need you",
  });
});

test("only a bad notice has a class of its own", () => {
  assert.strictEqual(noticeClass("bad"), "note bad");
  assert.strictEqual(noticeClass("warn"), "note");
});
