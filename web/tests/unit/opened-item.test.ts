import assert from "node:assert";
import { describe, test } from "vitest";

import type { Item } from "../../src/payloads.ts";
import type { Delivery } from "../../src/rules/item-rules.ts";
import {
  buttonsOf,
  endingOf,
  hasAnswerField,
  kindWords,
} from "../../src/rules/opened-item.ts";
import type { ItemShown } from "../../src/rules/opened-item.ts";

const item = (kind: string, more: Partial<Item> = {}): Item => ({
  id: "one",
  kind,
  status: "open",
  title: "One",
  ...more,
});
const delivery = (sendAgain: boolean): Delivery => ({
  tone: sendAgain ? "bad" : "",
  text: "",
  sendAgain,
  typed: null,
  trouble: sendAgain,
});
const buttons = (of: Item, more: Partial<ItemShown> = {}) =>
  buttonsOf({
    item: of,
    delivery: null,
    editing: false,
    close: false,
    gone: false,
    ...more,
  });

test("the kind is named in words, and one that the page does not know is an item", () => {
  assert.deepStrictEqual(
    ["decision", "action", "report", "pr", "waiting", "other"].map((kind) =>
      kindWords(item(kind)),
    ),
    ["Decision", "Action", "Report", "Pull request", "Waiting", "Item"],
  );
});

describe("the buttons at the foot, the main one first", () => {
  test("of a decision save the answer or close it", () => {
    assert.deepStrictEqual(buttons(item("decision"), { close: true }), [
      "save-answer",
      "close",
    ]);
  });

  test("of an action mark it as done, and take the tick back", () => {
    assert.deepStrictEqual(buttons(item("action")), [
      "mark-done",
      "copy-for-agent",
    ]);
    assert.deepStrictEqual(buttons(item("action", { user: { done: true } })), [
      "take-back-tick",
    ]);
  });

  test("of a report take it as read or open the field for a reply", () => {
    assert.deepStrictEqual(buttons(item("report")), ["got-it", "reply"]);
    assert.deepStrictEqual(buttons(item("report"), { editing: true }), [
      "send-reply",
      "leave-reply",
      "got-it",
    ]);
  });

  test("send an answer again only where that is offered", () => {
    const answered = item("decision", { user: { answer: "Yes" } });
    assert.strictEqual(
      buttons(answered, { delivery: delivery(true) })[0],
      "send-again",
    );
    assert.deepStrictEqual(buttons(answered, { delivery: delivery(false) }), [
      "change-answer",
      "copy-answer",
    ]);
  });

  test("are none for what the user has nothing to do with", () => {
    assert.deepStrictEqual(buttons(item("waiting")), []);
    assert.deepStrictEqual(buttons(item("pr")), []);
    assert.deepStrictEqual(buttons(item("action", { status: "done" })), []);
  });

  test("of a pull request deploy it only where the server says that it can be", () => {
    const deploy = { can: true };
    assert.deepStrictEqual(buttons(item("pr", { deploy })), ["deploy"]);
    assert.deepStrictEqual(
      buttons(item("pr", { deploy: { id: "7", state: "queued" } })),
      [],
    );
    assert.deepStrictEqual(buttons(item("pr", { deploy, status: "done" })), []);
    assert.deepStrictEqual(buttons(item("pr", { deploy }), { gone: true }), [
      "copy-typed",
    ]);
  });

  test("of an item that left the board only copy what was typed", () => {
    assert.deepStrictEqual(
      buttons(item("decision"), { close: true, gone: true }),
      ["copy-typed"],
    );
  });
});

test("an open decision has the field for an answer, a report only once a reply was asked for", () => {
  const field = (of: Item, more: Partial<ItemShown> = {}) =>
    hasAnswerField({ item: of, delivery: null, editing: false, ...more });
  assert.strictEqual(field(item("decision")), true);
  assert.strictEqual(
    field(item("decision"), { delivery: delivery(false) }),
    false,
  );
  assert.strictEqual(field(item("decision", { status: "done" })), false);
  assert.strictEqual(field(item("report")), false);
  assert.strictEqual(field(item("report"), { editing: true }), true);
  assert.strictEqual(field(item("action")), false);
});

test("a finished item says how it ended, and an answer when it was given", () => {
  const ended = (kind: string, more: Partial<Item> = {}) =>
    endingOf(
      item(kind, {
        status: "done",
        resolvedAt: "2026-01-02T00:00:00Z",
        ...more,
      }),
    );
  const resolved = "2026-01-02T00:00:00Z";
  const user = { answer: "Yes", at: "2026-01-01T00:00:00Z" };
  assert.deepStrictEqual(
    [
      ended("decision"),
      ended("decision", { user }),
      ended("report"),
      ended("report", { user }),
      ended("action"),
      ended("waiting", { status: "dropped" }),
    ],
    [
      { words: "Closed without an answer", at: resolved },
      { words: "Answered", at: user.at },
      { words: "Read", at: resolved },
      { words: "Replied", at: user.at },
      { words: "Done", at: resolved },
      { words: "Dropped", at: resolved },
    ],
  );
});
