import assert from "node:assert";
import { test } from "vitest";

import {
  countAttributes,
  noticeClass,
  placeCountAttributes,
} from "../../src/marks.ts";
import type { Counted } from "../../src/marks.ts";

const WORKING_STATE = { state: "working", label: "Claude is working" } as const;
const WAITING_STATE = { state: "waiting", label: "Waiting for you" } as const;

/* Each kind of count, with its tooltip and its label. */
const COUNTS: {
  counted: Counted;
  title: string;
  label: string;
}[] = [
  {
    counted: { ...WORKING_STATE, count: 2, toRead: 0 },
    title: "Needs you",
    label: "2 need you",
  },
  {
    counted: { ...WAITING_STATE, count: 2, toRead: 0 },
    title: "Waiting for you",
    label: "2 need you",
  },
  {
    counted: { ...WORKING_STATE, count: 2, toRead: 2 },
    title: "To read",
    label: "2 to read",
  },
  {
    counted: { ...WORKING_STATE, count: 3, toRead: 2 },
    title: "Needs you · 2 to read",
    label: "3 in all: 1 needs you, 2 to read",
  },
  {
    counted: { ...WAITING_STATE, count: 3, toRead: 2 },
    title: "Waiting for you · 2 to read",
    label: "3 in all: 1 needs you, 2 to read",
  },
];

test("the tooltip and label of a count tell deciding from reading", () => {
  for (const { counted, title, label } of COUNTS) {
    const name = `${counted.state}, ${label}`;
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

test("a count is quiet only where all it counts is there to be read", () => {
  const isQuiet = ({ class: classes }: { class: string }) =>
    classes.split(" ").includes("quiet");
  for (const [count, toRead, quiet] of [
    [2, 2, true],
    [3, 2, false],
    [1, 0, false],
  ] as const) {
    const name = `${toRead} of ${count} to read`;
    const counted = { count, toRead };
    assert.strictEqual(isQuiet(countAttributes(counted)), quiet, name);
    assert.strictEqual(isQuiet(placeCountAttributes(counted)), quiet, name);
  }
});

test("every count of a silenced session is quiet and says the same", () => {
  const counted = { count: 2, toRead: 0 };
  const silenced = { ...counted, silenced: true } as const;
  assert.deepStrictEqual(countAttributes(silenced), {
    ...countAttributes(counted),
    class: "count quiet count-mark",
  });
  assert.deepStrictEqual(placeCountAttributes(silenced), {
    ...placeCountAttributes(counted),
    class: "count quiet",
  });
});

test("only a bad notice has a class of its own", () => {
  assert.strictEqual(noticeClass("bad"), "note bad");
  assert.strictEqual(noticeClass("warn"), "note");
});
