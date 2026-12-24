"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const SessionState = require(
  path.join(__dirname, "..", "..", "session-state.js"),
);
const { shown, outcome, freshAt } = SessionState;

const SINCE = "2026-03-01T10:05:00.500Z";
const OUTCOME = "The report is written";
const FINISHED = {
  finishedAt: "2026-03-01T10:05:00Z",
  finishedNote: OUTCOME,
};

function session(state, overrides) {
  const { derived, ...own } = overrides || {};
  return {
    id: "s",
    updatedAt: "2026-03-01T10:02:00Z",
    derivedState: {
      state,
      since: SINCE,
      reason: "finished",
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
    [session("your_turn", FINISHED), {}, "finished", "Finished", OUTCOME],
  ];
  for (const [value, overrides, expectedKind, text, now] of cases) {
    assert.deepStrictEqual(shown(value, input(overrides)), {
      kind: expectedKind,
      text,
      since: SINCE,
      error: false,
      now: now || "",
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
  const done = session("your_turn", FINISHED);
  assert.strictEqual(kind(done, { needsYou: 1 }), "waiting");
});

test("finished work does not end a turn that is still running", () => {
  for (const state of ["working", "blocked"]) {
    assert.strictEqual(kind(session(state, FINISHED)), state);
  }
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

test("finished goes when the server clears it", () => {
  assert.strictEqual(kind(session("your_turn", FINISHED)), "finished");
  for (const finishedAt of [undefined, null, ""]) {
    const cleared = session("your_turn", { ...FINISHED, finishedAt });
    const result = shown(cleared, input());
    assert.strictEqual(result.kind, "your_turn", String(finishedAt));
    assert.strictEqual(result.now, "", String(finishedAt));
  }
});

test("a state, now and goal in the session's own words change nothing", () => {
  const own = { state: "done", now: "Own line", goal: "Own goal" };
  for (const state of ["blocked", "working", "your_turn"]) {
    assert.deepStrictEqual(
      shown(session(state, own), input()),
      shown(session(state), input()),
      state,
    );
  }
});

test("while working the now line is the derived one", () => {
  const derivedNow = { text: "Derived line", at: "2026-03-01T09:00:00.000Z" };
  const now = (state, overrides) =>
    shown(session(state, overrides), input()).now;
  assert.strictEqual(now("working", { derivedNow }), "Derived line");
  assert.strictEqual(now("working", { ...FINISHED, derivedNow }), "Derived line");
  assert.strictEqual(now("blocked", { derivedNow }), "");
  assert.strictEqual(now("your_turn", { derivedNow }), "");
  for (const none of [undefined, null, {}, { at: SINCE }]) {
    assert.strictEqual(now("working", { derivedNow: none }), "");
  }
});

test("finished work shows its outcome, also while items wait for the user", () => {
  const done = session("your_turn", FINISHED);
  assert.strictEqual(shown(done, input()).now, OUTCOME);
  assert.strictEqual(shown(done, input({ needsYou: 1 })).now, OUTCOME);
});

test("the outcome is that of finished work and may be missing", () => {
  assert.strictEqual(outcome(FINISHED), OUTCOME);
  assert.strictEqual(outcome({ finishedNote: OUTCOME }), "");
  assert.strictEqual(outcome({ ...FINISHED, finishedNote: null }), "");
  assert.strictEqual(outcome({}), "");
});

const EXCERPT = "\u2026the last words\nof the message";

test("the excerpt is shown while the turn is over", () => {
  const cases = [
    [session("your_turn", { excerpt: EXCERPT }), {}, "your_turn"],
    [session("your_turn", { excerpt: EXCERPT }), { needsYou: 1 }, "waiting"],
    [
      session("your_turn", { excerpt: EXCERPT, ...FINISHED }),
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
    const value = { id: "s", ...FINISHED, derivedState };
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
