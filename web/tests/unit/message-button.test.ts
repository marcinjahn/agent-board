import assert from "node:assert";
import { describe, test } from "vitest";

import { messageButton } from "../../src/rules/message-button.ts";
import type {
  MessageButtonFacts,
  MessageTarget,
} from "../../src/rules/message-button.ts";

const BOX: MessageTarget = { where: "overview", form: "box", ending: false };
const ENDING: MessageTarget = { where: "overview", form: "box", ending: true };
const LINE: MessageTarget = {
  where: "overview",
  form: "line",
  text: "Messages go through the terminal.",
};
const NONE: MessageTarget = { where: "overview", form: "none" };
const NOWHERE: MessageTarget = { where: "nowhere" };
const CONTROL: MessageTarget = { where: "control", field: "there" };

type State = MessageButtonFacts["undelivered"][number]["state"];

const lookOf = (
  target: MessageTarget,
  { draft = false, states = [] as State[] } = {},
) =>
  messageButton({
    target,
    hasDraft: draft,
    undelivered: states.map((state) => ({ state })),
  });

const PLAIN = {
  press: "open",
  isDimmed: false,
  name: "Message to the session",
  mark: null,
};
const UNAVAILABLE = {
  press: "none",
  isDimmed: true,
  name: "Message to the session, not available",
  mark: null,
};
const FAILED = {
  name: "Message to the session, a message was not delivered",
  mark: "bad",
};
const UNCONFIRMED = {
  name: "Message to the session, a message is not confirmed",
  mark: "warn",
};

describe("beside a session that takes messages", () => {
  test("the button opens the box", () => {
    assert.deepStrictEqual(lookOf(BOX), PLAIN);
  });

  test("a draft is marked", () => {
    assert.deepStrictEqual(lookOf(BOX, { draft: true }), {
      ...PLAIN,
      name: "Message to the session, a draft waits",
      mark: "draft",
    });
  });

  test.each<[State[], object]>([
    [["failed"], FAILED],
    [["unconfirmed"], UNCONFIRMED],
    [["unknown"], UNCONFIRMED],
    [["unconfirmed", "failed"], FAILED],
    [["sending", "unknown"], UNCONFIRMED],
  ])("messages that are %s are marked before a draft", (states, marked) => {
    assert.deepStrictEqual(lookOf(BOX, { states }), { ...PLAIN, ...marked });
    assert.deepStrictEqual(lookOf(BOX, { states, draft: true }), {
      ...PLAIN,
      ...marked,
    });
  });

  test("a message still being sent has no mark", () => {
    assert.deepStrictEqual(lookOf(BOX, { states: ["sending"] }), PLAIN);
  });
});

describe("beside a session that takes no messages here", () => {
  const SAID = {
    press: "open",
    isDimmed: true,
    name: "Messages: Messages go through the terminal.",
    mark: null,
  };

  test("the button says why, with no mark for a draft", () => {
    assert.deepStrictEqual(lookOf(LINE), SAID);
    assert.deepStrictEqual(lookOf(LINE, { draft: true }), SAID);
  });

  test("a message left to the user is marked", () => {
    assert.deepStrictEqual(lookOf(LINE, { states: ["failed"], draft: true }), {
      ...SAID,
      ...FAILED,
    });
  });
});

describe("beside a session that nothing is said of", () => {
  test("there is nothing to open", () => {
    assert.deepStrictEqual(lookOf(NONE), UNAVAILABLE);
    assert.deepStrictEqual(lookOf(NONE, { draft: true }), UNAVAILABLE);
  });

  test("messages that did not arrive can be opened", () => {
    assert.deepStrictEqual(lookOf(NONE, { states: ["unknown"] }), {
      press: "open",
      isDimmed: true,
      ...UNCONFIRMED,
    });
    assert.deepStrictEqual(lookOf(NONE, { states: ["sending"] }), {
      ...PLAIN,
      isDimmed: true,
    });
  });
});

describe.each([
  ["that starts", NOWHERE],
  ["that ends", ENDING],
  ["whose Control has no field", { where: "control", field: "absent" }],
  ["whose Control has its field off", { where: "control", field: "disabled" }],
] as [string, MessageTarget][])("beside a session %s", (_, target) => {
  test("a press does nothing, and a draft is not marked", () => {
    assert.deepStrictEqual(lookOf(target), UNAVAILABLE);
    assert.deepStrictEqual(lookOf(target, { draft: true }), UNAVAILABLE);
  });

  test("a message left to the user is still marked", () => {
    assert.deepStrictEqual(lookOf(target, { states: ["failed"] }), {
      ...UNAVAILABLE,
      ...FAILED,
    });
  });
});

describe("in Control", () => {
  const FOCUSES = { ...PLAIN, press: "focus" };

  test("the button leads to the field there, and says nothing of a draft", () => {
    assert.deepStrictEqual(lookOf(CONTROL), FOCUSES);
    assert.deepStrictEqual(lookOf(CONTROL, { draft: true }), FOCUSES);
  });

  test("a message left to the user is marked", () => {
    assert.deepStrictEqual(lookOf(CONTROL, { states: ["unconfirmed"] }), {
      ...FOCUSES,
      ...UNCONFIRMED,
    });
  });
});
