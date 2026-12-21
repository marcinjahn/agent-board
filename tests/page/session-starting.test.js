"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const SessionStarting = require(
  path.join(__dirname, "..", "..", "session-starting.js"),
);
const { afterStart, decide } = SessionStarting;

function input(overrides) {
  return {
    listed: false,
    lookup: { sid: null, running: true },
    sidLive: false,
    connection: "open",
    ended: null,
    ...overrides,
  };
}

test("a start reply with startingTerminal true opens the starting view", () => {
  assert.strictEqual(
    afterStart({ name: "a", startingTerminal: true }),
    "starting",
  );
  assert.strictEqual(
    afterStart({ name: "a", warning: "w", startingTerminal: true }),
    "starting",
  );
});

test("a start reply without startingTerminal keeps the waiting line", () => {
  assert.strictEqual(afterStart({ name: "a" }), "wait");
  assert.strictEqual(afterStart({}), "wait");
  assert.strictEqual(afterStart(null), "wait");
});

test("a startingTerminal that is not true keeps the waiting line", () => {
  for (const value of ["true", 1, null, false, {}, []]) {
    assert.strictEqual(
      afterStart({ name: "a", startingTerminal: value }),
      "wait",
      JSON.stringify(value),
    );
  }
});

test("a session that ended is reported with its exit status", () => {
  assert.deepStrictEqual(decide(input({ ended: { exitCode: 1 } })), {
    action: "ended",
    exitCode: 1,
  });
  assert.deepStrictEqual(decide(input({ ended: { exitCode: 0 } })), {
    action: "ended",
    exitCode: 0,
  });
});

test("a session that ended without a known status is reported without one", () => {
  assert.deepStrictEqual(decide(input({ ended: { exitCode: null } })), {
    action: "ended",
    exitCode: null,
  });
});

test("ended wins over listed", () => {
  assert.deepStrictEqual(
    decide(input({ listed: true, ended: { exitCode: 1 } })),
    { action: "ended", exitCode: 1 },
  );
});

test("ended wins over a lookup that names a live session", () => {
  assert.deepStrictEqual(
    decide(
      input({
        lookup: { sid: "s", running: true },
        sidLive: true,
        ended: { exitCode: null },
      }),
    ),
    { action: "ended", exitCode: null },
  );
});

test("a listed name stays, whatever the connection", () => {
  for (const connection of ["open", "connecting", "lost"]) {
    assert.deepStrictEqual(
      decide(input({ listed: true, lookup: null, connection })),
      { action: "stay" },
      connection,
    );
  }
});

test("listed wins over a lookup that names a live session", () => {
  assert.deepStrictEqual(
    decide(
      input({
        listed: true,
        lookup: { sid: "s", running: true },
        sidLive: true,
      }),
    ),
    { action: "stay" },
  );
});

test("listed wins over a lookup of a session that is not running", () => {
  assert.deepStrictEqual(
    decide(input({ listed: true, lookup: { sid: null, running: false } })),
    { action: "stay" },
  );
});

test("a name that is not listed and not looked up yet is asked for", () => {
  assert.deepStrictEqual(decide(input({ lookup: null })), { action: "ask" });
});

test("a lookup that failed is asked for again, even over a lost connection", () => {
  assert.deepStrictEqual(
    decide(input({ lookup: null, connection: "lost" })),
    { action: "ask" },
  );
});

test("a session whose sid is live is followed", () => {
  assert.deepStrictEqual(
    decide(
      input({ lookup: { sid: "s1", running: true }, sidLive: true }),
    ),
    { action: "follow", sid: "s1" },
  );
});

test("a session is followed after its host is gone, once its sid is live", () => {
  assert.deepStrictEqual(
    decide(
      input({ lookup: { sid: "s1", running: false }, sidLive: true }),
    ),
    { action: "follow", sid: "s1" },
  );
});

test("a sid that is not live yet stays, running or not", () => {
  for (const running of [true, false]) {
    for (const connection of ["open", "connecting", "lost"]) {
      assert.deepStrictEqual(
        decide(
          input({
            lookup: { sid: "s1", running },
            sidLive: false,
            connection,
          }),
        ),
        { action: "stay" },
        running + " " + connection,
      );
    }
  }
});

test("a session host that is gone without a link has ended, with no status", () => {
  for (const connection of ["open", "connecting", "lost"]) {
    assert.deepStrictEqual(
      decide(
        input({ lookup: { sid: null, running: false }, connection }),
      ),
      { action: "ended", exitCode: null },
      connection,
    );
  }
});

test("a lost connection to a running session without a link or a listing is forgotten", () => {
  assert.deepStrictEqual(decide(input({ connection: "lost" })), {
    action: "forgotten",
  });
});

test("a connection that is open or connecting stays", () => {
  for (const connection of ["open", "connecting"]) {
    assert.deepStrictEqual(
      decide(input({ connection })),
      { action: "stay" },
      connection,
    );
  }
});
