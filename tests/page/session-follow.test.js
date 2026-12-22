"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const SessionFollow = require(
  path.join(__dirname, "..", "..", "session-follow.js"),
);
const { MAX_STEPS, WAIT_POLLS, target, decide, terminalSwitch } =
  SessionFollow;

const LIVE = { live: true, controllable: true };
const ENDING = { live: false, controllable: true };
const KEPT = { live: false, controllable: false };

function session(id, state) {
  return { id, ...state };
}

function input(overrides) {
  return {
    sid: "A",
    view: "control",
    sessions: [],
    moved: {},
    terminalShown: true,
    connectionOpen: true,
    endedByConnection: false,
    heldPolls: 0,
    ...overrides,
  };
}

test("exports the limits", () => {
  assert.strictEqual(MAX_STEPS, 10);
  assert.strictEqual(WAIT_POLLS, 2);
});

for (const view of ["control", "decisions"]) {
  test(`a session that is gone and moved is followed, keeping the ${view} view`, () => {
    assert.deepStrictEqual(
      decide(
        input({
          view,
          sessions: [session("B", LIVE)],
          moved: { A: "B" },
        }),
      ),
      { action: "follow", sid: "B", view },
    );
  });
}

test("a session that is gone and not moved stays", () => {
  assert.deepStrictEqual(
    decide(input({ sessions: [session("B", LIVE)], moved: {} })),
    { action: "stay" },
  );
});

for (const [name, moved] of [
  ["absent", undefined],
  ["null", null],
  ["empty", {}],
  ["a string", "A"],
]) {
  test(`moved that is ${name} stays`, () => {
    assert.deepStrictEqual(
      decide(input({ sessions: [session("B", LIVE)], moved })),
      { action: "stay" },
    );
    assert.strictEqual(target("A", [session("B", LIVE)], moved), null);
  });
}

test("a kept session with its terminal on screen is followed", () => {
  assert.deepStrictEqual(
    decide(
      input({
        sessions: [session("A", KEPT), session("B", LIVE)],
        moved: { A: "B" },
        terminalShown: true,
      }),
    ),
    { action: "follow", sid: "B", view: "control" },
  );
});

test("a kept session with only the Decisions view shown stays", () => {
  assert.deepStrictEqual(
    decide(
      input({
        view: "decisions",
        sessions: [session("A", KEPT), session("B", LIVE)],
        moved: { A: "B" },
        terminalShown: false,
      }),
    ),
    { action: "stay" },
  );
});

test("a chain A to B to C with B kept is followed to C", () => {
  assert.deepStrictEqual(
    decide(
      input({
        sessions: [session("B", KEPT), session("C", LIVE)],
        moved: { A: "B", B: "C" },
      }),
    ),
    { action: "follow", sid: "C", view: "control" },
  );
});

test("a circle A to B to A is followed to B and terminates", () => {
  const sessions = [session("A", KEPT), session("B", LIVE)];
  assert.strictEqual(target("A", sessions, { A: "B", B: "A" }), "B");
  assert.deepStrictEqual(
    decide(input({ sessions, moved: { A: "B", B: "A" } })),
    { action: "follow", sid: "B", view: "control" },
  );
});

test("a chain longer than MAX_STEPS stops after MAX_STEPS steps", () => {
  const ids = [];
  const moved = {};
  for (let i = 0; i <= MAX_STEPS + 3; i++) ids.push(`S${i}`);
  for (let i = 0; i < ids.length - 1; i++) moved[ids[i]] = ids[i + 1];
  const sessions = ids.map((id) => session(id, LIVE));
  assert.strictEqual(target("S0", sessions, moved), `S${MAX_STEPS}`);
});

test("a target that is not in sessions stays", () => {
  assert.strictEqual(target("A", [], { A: "B" }), null);
  assert.deepStrictEqual(decide(input({ sessions: [], moved: { A: "B" } })), {
    action: "stay",
  });
});

test("a chain whose second step is not in sessions is followed to the first", () => {
  assert.strictEqual(
    target("A", [session("B", LIVE)], { A: "B", B: "C" }),
    "B",
  );
});

test("a target that has itself ended is followed", () => {
  const sessions = [session("B", ENDING)];
  assert.strictEqual(target("A", sessions, { A: "B" }), "B");
  assert.deepStrictEqual(decide(input({ sessions, moved: { A: "B" } })), {
    action: "follow",
    sid: "B",
    view: "control",
  });
});

test("a live session with a stale entry in moved stays", () => {
  assert.deepStrictEqual(
    decide(
      input({
        sessions: [session("A", LIVE), session("B", LIVE)],
        moved: { A: "B" },
      }),
    ),
    { action: "stay" },
  );
});

test("the page holds twice between the two hooks, then stays", () => {
  const base = { sessions: [session("A", ENDING)], moved: {} };
  assert.deepStrictEqual(decide(input({ ...base, heldPolls: 0 })), {
    action: "hold",
  });
  assert.deepStrictEqual(decide(input({ ...base, heldPolls: 1 })), {
    action: "hold",
  });
  assert.deepStrictEqual(decide(input({ ...base, heldPolls: WAIT_POLLS })), {
    action: "stay",
  });
});

test("after a hold, the move with the session gone is followed", () => {
  assert.deepStrictEqual(
    decide(
      input({
        sessions: [session("B", LIVE)],
        moved: { A: "B" },
        heldPolls: 1,
      }),
    ),
    { action: "follow", sid: "B", view: "control" },
  );
});

test("after a hold, the move with the session kept is followed", () => {
  assert.deepStrictEqual(
    decide(
      input({
        sessions: [session("A", KEPT), session("B", LIVE)],
        moved: { A: "B" },
        heldPolls: 1,
        terminalShown: true,
      }),
    ),
    { action: "follow", sid: "B", view: "control" },
  );
});

test("a session the server said ended is not held", () => {
  for (const connectionOpen of [true, false]) {
    assert.deepStrictEqual(
      decide(
        input({
          sessions: [session("A", ENDING)],
          endedByConnection: true,
          connectionOpen,
        }),
      ),
      { action: "stay" },
    );
  }
});

test("a session without a terminal connection is not held", () => {
  assert.deepStrictEqual(
    decide(
      input({ sessions: [session("A", ENDING)], connectionOpen: false }),
    ),
    { action: "stay" },
  );
});

test("a session whose terminal is not shown is not held", () => {
  assert.deepStrictEqual(
    decide(
      input({ sessions: [session("A", ENDING)], terminalShown: false }),
    ),
    { action: "stay" },
  );
});

test("only own properties of moved are read", () => {
  const moved = Object.create({ A: "B" });
  const sessions = [session("B", LIVE)];
  assert.strictEqual(target("A", sessions, moved), null);
  assert.deepStrictEqual(decide(input({ sessions, moved })), {
    action: "stay",
  });
});

function switched(overrides) {
  return terminalSwitch({
    state: "live",
    from: "A",
    shown: "A",
    focusInTerminal: true,
    ...overrides,
  });
}

test("following a moved session keeps the size, the message, and the focus that was in the terminal", () => {
  assert.deepStrictEqual(switched({}), {
    keepSize: true,
    focus: true,
    keepMessage: true,
  });
});

test("a starting session that registered keeps the size, and the focus that was in the terminal", () => {
  assert.deepStrictEqual(
    switched({ from: "starting:board-1", shown: "starting:board-1" }),
    { keepSize: true, focus: true, keepMessage: true },
  );
});

test("a focus outside the terminal is left alone when the page follows a session", () => {
  for (const sid of ["A", "starting:board-1"]) {
    assert.deepStrictEqual(
      switched({ from: sid, shown: sid, focusInTerminal: false }),
      { keepSize: true, focus: false, keepMessage: true },
    );
  }
});

for (const [name, overrides] of [
  ["another session's tab", { from: null }],
  ["the first session shown", { from: null, shown: null }],
  ["no session", { from: null, state: null }],
  ["a session that ended", { from: null, state: "ended" }],
  ["a followed session that has ended", { state: "ended" }],
  ["a Control view without a terminal", { state: "not controllable" }],
  ["a follow from a session that was not on screen", { shown: "C" }],
]) {
  test(`${name} takes over neither size, focus nor message`, () => {
    assert.deepStrictEqual(switched(overrides), {
      keepSize: false,
      focus: false,
      keepMessage: false,
    });
  });
}
