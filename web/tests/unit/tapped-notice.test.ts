import assert from "node:assert";
import { test } from "vitest";

import { landingOf } from "../../src/rules/tapped-notice.ts";
import type { TappedNotice } from "../../src/rules/tapped-notice.ts";

/* Where a tap leads on a board of the sessions `a`, where `one` waits, and `b`, which has no
   terminal and was `old` before. */
function landing(notice: Partial<TappedNotice>, { readerMoved = false } = {}) {
  return landingOf({
    notice: { sid: "a", view: null, item: null, ...notice },
    readerMoved,
    sessions: [{ id: "a" }, { id: "b" }],
    moved: { old: "b" },
    waiting: (sid) => (sid === "a" ? ["one"] : ["two"]),
    hasControl: (sid) => sid === "a",
  });
}

test("an item that waits is gone to in the Overview", () => {
  assert.deepStrictEqual(landing({ item: "one" }), {
    sid: "a",
    view: "overview",
    jump: { item: "one" },
  });
});

test("an item that is answered, closed, unknown or not found by the search leads to the top of its session", () => {
  assert.deepStrictEqual(landing({ item: "answered" }), {
    sid: "a",
    view: "overview",
    jump: { item: null },
  });
});

test("a notice of no item leads to its session in the view it names", () => {
  assert.deepStrictEqual(landing({}), { sid: "a", view: null, jump: null });
  assert.deepStrictEqual(landing({ view: "control" }), {
    sid: "a",
    view: "control",
    jump: null,
  });
});

test("a session without a terminal opens in the view remembered for it", () => {
  assert.deepStrictEqual(landing({ sid: "b", view: "control" }), {
    sid: "b",
    view: null,
    jump: null,
  });
});

test("a session that goes on under another id is followed, and the item found there", () => {
  assert.deepStrictEqual(landing({ sid: "old", item: "two" }), {
    sid: "b",
    view: "overview",
    jump: { item: "two" },
  });
});

test("a session that is gone leads nowhere", () => {
  assert.strictEqual(landing({ sid: "gone", item: "one" }), null);
});

test("a reader who has moved on is not scrolled", () => {
  assert.deepStrictEqual(landing({ item: "one" }, { readerMoved: true }), {
    sid: "a",
    view: "overview",
    jump: null,
  });
});
