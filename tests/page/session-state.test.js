"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const SessionState = require(
  path.join(__dirname, "..", "..", "session-state.js"),
);
const { shown, freshAt } = SessionState;

const SINCE = "2026-03-01T10:05:00.500Z";
const TURN_START = "2026-03-01T10:00:00.700Z";

function session(state, overrides) {
  const { derived, ...own } = overrides || {};
  return {
    id: "s",
    updatedAt: "2026-03-01T10:02:00Z",
    derivedState: {
      state,
      since: SINCE,
      reason: "finished",
      turnStartedAt: TURN_START,
      ...derived,
    },
    ...own,
  };
}

function input(overrides) {
  return {
    live: true,
    ended: false,
    needsYou: 0,
    now: Date.parse("2026-03-01T10:06:00Z"),
    ...overrides,
  };
}

function kind(value, overrides) {
  return shown(value, input(overrides)).kind;
}

test("each derived state has its kind and text", () => {
  const cases = [
    [session("blocked"), {}, "blocked", "Blocked in the terminal"],
    [session("working"), {}, "working", "Claude is working"],
    [session("your_turn"), {}, "your_turn", "Your turn"],
    [session("your_turn"), { needsYou: 2 }, "waiting", "Waiting for you"],
    [session("your_turn", { state: "done" }), {}, "finished", "Finished"],
  ];
  for (const [value, overrides, expectedKind, text] of cases) {
    assert.deepStrictEqual(shown(value, input(overrides)), {
      kind: expectedKind,
      text,
      since: SINCE,
      error: false,
      now: "",
      excerpt: "",
    });
  }
});

test("blocked comes before the items the user owes", () => {
  assert.strictEqual(kind(session("blocked"), { needsYou: 1 }), "blocked");
});

test("the items the user owes come after working and before finished", () => {
  assert.strictEqual(kind(session("working"), { needsYou: 1 }), "working");
  assert.strictEqual(kind(session("your_turn"), { needsYou: 1 }), "waiting");
  const done = session("your_turn", { state: "done" });
  assert.strictEqual(kind(done, { needsYou: 1 }), "waiting");
});

test("a done state does not end a turn that is still running", () => {
  const working = session("working", { state: "done" });
  assert.strictEqual(kind(working), "working");
});

test("a turn that stopped on an error says so", () => {
  const failed = session("your_turn", { derived: { reason: "error" } });
  assert.deepStrictEqual(shown(failed, input()), {
    kind: "your_turn",
    text: "Your turn: the last turn stopped on an error",
    since: SINCE,
    error: true,
    now: "",
    excerpt: "",
  });
});

test("done written before the turn that ended is not finished", () => {
  const before = session("your_turn", {
    state: "done",
    updatedAt: "2026-03-01T09:59:59Z",
  });
  assert.strictEqual(kind(before), "your_turn");
});

test("done written in the turn or after it is finished", () => {
  for (const updatedAt of [
    "2026-03-01T10:00:00Z",
    "2026-03-01T10:02:00Z",
    "2026-03-01T10:07:00Z",
  ]) {
    const done = session("your_turn", { state: "done", updatedAt });
    assert.strictEqual(kind(done), "finished", updatedAt);
  }
});

test("done without a readable turn start or write time is not finished", () => {
  for (const turnStartedAt of [undefined, null, "soon", 5]) {
    const done = session("your_turn", {
      state: "done",
      derived: { turnStartedAt },
    });
    assert.strictEqual(kind(done), "your_turn", String(turnStartedAt));
  }
  const unwritten = session("your_turn", {
    state: "done",
    updatedAt: undefined,
  });
  assert.strictEqual(kind(unwritten), "your_turn");
});

function working(overrides) {
  return session("working", {
    now: "Own line",
    derivedNow: { text: "Derived line", at: "2026-03-01T10:03:00.000Z" },
    ...overrides,
  });
}

function nowOf(value, overrides) {
  return shown(value, input(overrides)).now;
}

test("while working the derived now wins when it is later than the write", () => {
  assert.strictEqual(nowOf(working()), "Derived line");
  assert.strictEqual(nowOf(working(), { needsYou: 1 }), "Derived line");
  const sameSecond = working({
    derivedNow: { text: "Derived line", at: "2026-03-01T10:02:00.001Z" },
  });
  assert.strictEqual(nowOf(sameSecond), "Derived line");
});

test("while working the own now wins when it is not older", () => {
  for (const at of [
    "2026-03-01T10:01:59.999Z",
    "2026-03-01T10:02:00.000Z",
    undefined,
    "soon",
  ]) {
    const value = working({ derivedNow: { text: "Derived line", at } });
    assert.strictEqual(nowOf(value), "Own line", String(at));
  }
});

test("while working a session without its own now takes the derived one", () => {
  for (const at of ["2026-03-01T09:00:00.000Z", undefined]) {
    const value = working({
      now: "",
      excerpt: "",
      derivedNow: { text: "Derived line", at },
    });
    assert.strictEqual(nowOf(value), "Derived line", String(at));
  }
});

test("a derived now with a time wins over a write without one", () => {
  assert.strictEqual(nowOf(working({ updatedAt: undefined })), "Derived line");
});

test("an empty or missing derived now leaves the own one", () => {
  for (const derivedNow of [
    undefined,
    null,
    { at: "2026-03-01T10:03:00.000Z" },
  ]) {
    assert.strictEqual(nowOf(working({ derivedNow })), "Own line");
  }
});

test("in every other kind the session's own now is shown", () => {
  const derivedNow = {
    text: "Derived line",
    at: "2026-03-01T10:03:00.000Z",
  };
  const own = { now: "Own line", derivedNow };
  assert.strictEqual(nowOf(session("blocked", own)), "Own line");
  assert.strictEqual(nowOf(session("your_turn", own)), "Own line");
  assert.strictEqual(nowOf(session("your_turn", { derivedNow })), "");
});

const EXCERPT = "\u2026the last words\nof the message";

test("the excerpt is shown while the turn is over", () => {
  const cases = [
    [session("your_turn", { excerpt: EXCERPT }), {}, "your_turn"],
    [session("your_turn", { excerpt: EXCERPT }), { needsYou: 1 }, "waiting"],
    [
      session("your_turn", { excerpt: EXCERPT, state: "done" }),
      {},
      "finished",
    ],
  ];
  for (const [value, overrides, expected] of cases) {
    const result = shown(value, input(overrides));
    assert.strictEqual(result.kind, expected);
    assert.strictEqual(result.excerpt, EXCERPT, expected);
  }
});

test("the excerpt is not shown while blocked or working", () => {
  for (const state of ["blocked", "working"]) {
    const value = session(state, { excerpt: EXCERPT });
    assert.strictEqual(shown(value, input()).excerpt, "", state);
  }
});

test("a turn that stopped on an error shows no excerpt", () => {
  const failed = session("your_turn", {
    excerpt: EXCERPT,
    derived: { reason: "error" },
  });
  assert.strictEqual(shown(failed, input()).excerpt, "");
});

test("a missing or malformed excerpt is empty", () => {
  for (const excerpt of [undefined, null, 5, {}, ["words"]]) {
    const value = session("your_turn", { excerpt });
    assert.strictEqual(shown(value, input()).excerpt, "", String(excerpt));
  }
});

test("a session without a derived state shows nothing of the rule", () => {
  for (const derivedState of [undefined, null, "working", {}]) {
    const value = { id: "s", state: "working", derivedState };
    assert.strictEqual(shown(value, input({ needsYou: 1 })), null);
  }
});

test("an unknown derived state shows nothing of the rule", () => {
  assert.strictEqual(shown(session("paused"), input({ needsYou: 1 })), null);
});

test("an ended session shows nothing of the rule", () => {
  for (const state of ["working", "blocked", "your_turn"]) {
    assert.strictEqual(
      shown(session(state), input({ ended: true, live: false })),
      null,
    );
  }
});

test("missing and unreadable times do not throw", () => {
  const value = session("working", {
    updatedAt: 12,
    derivedState: { state: "working" },
    derivedNow: { text: "Derived line", at: {} },
  });
  assert.deepStrictEqual(shown(value, input()), {
    kind: "working",
    text: "Claude is working",
    since: "",
    error: false,
    now: "Derived line",
    excerpt: "",
  });
  assert.strictEqual(freshAt(value), "");
});

test("freshAt is the latest of the write, the state and the derived now", () => {
  const times = [
    "2026-03-01T10:00:00Z",
    "2026-03-01T10:00:00.001Z",
    "2026-03-01T10:00:01.000Z",
  ];
  for (const [updatedAt, since, at] of [
    [times[2], times[0], times[1]],
    [times[0], times[2], times[1]],
    [times[0], times[1], times[2]],
  ]) {
    const value = {
      updatedAt,
      derivedState: { state: "working", since },
      derivedNow: { text: "Derived line", at },
    };
    assert.strictEqual(freshAt(value), times[2]);
  }
});

test("freshAt passes over missing and unreadable times", () => {
  assert.strictEqual(freshAt({}), "");
  assert.strictEqual(
    freshAt({ updatedAt: "2026-03-01T10:00:00Z" }),
    "2026-03-01T10:00:00Z",
  );
  assert.strictEqual(
    freshAt({
      updatedAt: "soon",
      derivedState: { since: SINCE },
      derivedNow: null,
    }),
    SINCE,
  );
});
