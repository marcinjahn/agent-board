import assert from "node:assert";
import { test } from "vitest";

import * as SessionState from "../../src/rules/session-state.ts";
import type {
  StateFacts,
  StateName,
  Trouble,
} from "../../src/rules/session-state.ts";

const { shown } = SessionState;

const MINUTE = 60 * 1000;
const NOW = Date.parse("2026-03-01T10:06:00Z");
const SINCE = "2026-03-01T10:05:00.500Z";
const LONG_AGO = "2026-03-01T08:00:00Z";
const OUTCOME = "The report is written";
const DOING = "Running the tests";
const FINISHED = {
  finishedAt: "2026-03-01T10:05:00Z",
  finishedNote: OUTCOME,
};
const ERROR = { derived: { reason: "error" } };
const OLD = { updatedAt: LONG_AGO, derived: { since: LONG_AGO } };

type Fields = Record<string, unknown>;

type Deliveries = StateFacts["deliveries"];

const BAD_DELIVERY: Deliveries[number] = {
  trouble: true,
  tone: "bad",
  text: "Could not deliver.",
};
const WARN_DELIVERY: Deliveries[number] = {
  trouble: true,
  tone: "warn",
  text: "Sent, not confirmed.",
};
const GOOD_DELIVERY: Deliveries[number] = {
  trouble: false,
  tone: "",
  text: "Delivered.",
};

const UNREADABLE_SIGN: Trouble = {
  text: "This board could not be read",
  tone: "bad",
};
const BAD_SIGN: Trouble = { text: "Could not deliver.", tone: "bad" };
const WARN_SIGN: Trouble = { text: "Sent, not confirmed.", tone: "warn" };
const FAILED_SIGN: Trouble = { text: "Could not be ended", tone: "bad" };

function session(
  state: string,
  overrides?: Fields & { derived?: Fields },
): Fields {
  const { derived, ...own } = overrides || {};
  return {
    id: "s",
    updatedAt: "2026-03-01T10:02:00Z",
    derivedState: { state, since: SINCE, reason: "finished", ...derived },
    ...own,
  };
}

function facts(overrides?: Partial<StateFacts>): StateFacts {
  return {
    ended: false,
    ending: null,
    over: false,
    needsYou: 0,
    count: 0,
    toRead: 0,
    deliveries: [],
    now: NOW,
    ...overrides,
  };
}

function show(value: unknown, overrides?: Partial<StateFacts>) {
  return shown(value, facts(overrides));
}

function stateOf(value: unknown, overrides?: Partial<StateFacts>) {
  return show(value, overrides).state;
}

const STARTING = { id: "s", starting: true };

/* One session and its facts for each state. */
const EXAMPLES: Record<StateName, [Fields, Partial<StateFacts>]> = {
  ended: [session("your_turn"), { ended: true }],
  ending: [session("your_turn"), { ending: "ending" }],
  starting: [STARTING, {}],
  blocked: [session("blocked"), {}],
  quiet: [session("working", OLD), {}],
  working: [session("working"), {}],
  waiting: [session("your_turn"), { needsYou: 2, count: 2 }],
  finished: [session("your_turn", FINISHED), {}],
  error: [session("your_turn", ERROR), {}],
  your_turn: [session("your_turn"), {}],
  none: [{ id: "s" }, {}],
};

test("each state has its label and header text", () => {
  const stopped = "Your turn: the last turn stopped on an error";
  const quiet = "Working, no word";
  const cases: [StateName, string, string][] = [
    ["ended", "Ended", "Session ended"],
    ["ending", "Ending…", "Ending…"],
    ["starting", "Starting", "Starting"],
    ["blocked", "Blocked in the terminal", "Blocked in the terminal"],
    ["quiet", quiet, quiet],
    ["working", "Claude is working", "Claude is working"],
    ["waiting", "Waiting for you", "Waiting for you"],
    ["finished", "Finished", "Finished"],
    ["error", "Stopped on an error", stopped],
    ["your_turn", "Your turn", "Your turn"],
    ["none", "", "Idle"],
  ];
  assert.deepStrictEqual(
    cases.map(([state]) => state),
    Object.keys(EXAMPLES),
  );
  for (const [state, label, headerText] of cases) {
    const result = show(...EXAMPLES[state]);
    assert.deepStrictEqual(
      [result.state, result.label, result.headerText],
      [state, label, headerText],
    );
  }
});

test("a stop on an error of a known kind says it in label and header text", () => {
  const { label, headerText } = show(
    session("your_turn", {
      derived: { reason: "error", errorKind: "rate_limit" },
    }),
  );
  assert.deepStrictEqual(
    [label, headerText],
    [
      "Stopped on an error: the rate limit was reached",
      "Your turn: the last turn stopped on an error: the rate limit was reached",
    ],
  );
});

test("a kind of error the page does not know reads as none", () => {
  for (const errorKind of ["unknown", "constructor", 5, null]) {
    const derived = { reason: "error", errorKind };
    assert.strictEqual(
      show(session("your_turn", { derived })).label,
      "Stopped on an error",
      String(errorKind),
    );
  }
});

test("an ended session is ended whatever else holds", () => {
  for (const [state, [value, own]] of Object.entries(EXAMPLES)) {
    assert.strictEqual(stateOf(value, { ...own, ended: true }), "ended", state);
  }
  assert.strictEqual(stateOf(STARTING, { over: true, ended: true }), "ended");
});

test("a session being ended is ending whatever its derived state", () => {
  for (const [state, [value, own]] of Object.entries(EXAMPLES)) {
    if (state === "ended") continue;
    const result = stateOf(value, { ...own, ending: "ending" });
    assert.strictEqual(result, "ending", state);
  }
});

test("a starting session comes before its derived state", () => {
  for (const [state, [value, own]] of Object.entries(EXAMPLES)) {
    if (state === "ended" || state === "ending") continue;
    const result = stateOf({ ...value, starting: true }, own);
    assert.strictEqual(result, "starting", state);
  }
});

test("a starting session that is over is in no state and has no trouble", () => {
  for (const ending of [null, "ending", "failed"] as const) {
    const result = show(STARTING, {
      over: true,
      ending,
      deliveries: [BAD_DELIVERY],
    });
    assert.strictEqual(result.state, "none", String(ending));
    assert.strictEqual(result.trouble, null, String(ending));
  }
});

test("over says nothing of a session that is not starting", () => {
  assert.strictEqual(stateOf(session("working"), { over: true }), "working");
});

test("of the derived states the earlier one wins", () => {
  const cases: [string, Fields, Partial<StateFacts>, StateName][] = [
    ["blocked with old times", session("blocked", OLD), {}, "blocked"],
    ["blocked, items", session("blocked"), { needsYou: 1 }, "blocked"],
    ["blocked, finished", session("blocked", FINISHED), {}, "blocked"],
    ["blocked, error", session("blocked", ERROR), {}, "blocked"],
    ["quiet, items", session("working", OLD), { needsYou: 1 }, "quiet"],
    [
      "quiet, finished",
      session("working", { ...OLD, ...FINISHED }),
      {},
      "quiet",
    ],
    ["working, items", session("working"), { needsYou: 1 }, "working"],
    ["working, finished", session("working", FINISHED), {}, "working"],
    ["working, error", session("working", ERROR), {}, "working"],
    [
      "items, finished",
      session("your_turn", FINISHED),
      { needsYou: 1 },
      "waiting",
    ],
    ["items, error", session("your_turn", ERROR), { needsYou: 1 }, "error"],
    [
      "finished, error",
      session("your_turn", { ...FINISHED, ...ERROR }),
      {},
      "error",
    ],
    ["your turn with old times", session("your_turn", OLD), {}, "your_turn"],
  ];
  for (const [name, value, overrides, expected] of cases) {
    assert.strictEqual(stateOf(value, overrides), expected, name);
  }
});

test("finished goes when the server clears it", () => {
  for (const finishedAt of [undefined, null, ""]) {
    const result = show(session("your_turn", { ...FINISHED, finishedAt }));
    assert.strictEqual(result.state, "your_turn", String(finishedAt));
    assert.strictEqual(result.result, "", String(finishedAt));
  }
});

test("a working session is quiet once nothing was heard for more than 30 minutes", () => {
  const at = (ms: number) => new Date(ms).toISOString();
  const limit = at(NOW - 30 * MINUTE);
  const past = at(NOW - 30 * MINUTE - 1);
  const cases: [string, unknown, unknown, unknown, StateName][] = [
    ["all at the limit", limit, limit, limit, "working"],
    ["all past the limit", past, past, past, "quiet"],
    ["written within it", limit, past, past, "working"],
    ["state begun within it", past, limit, past, "working"],
    ["now line within it", past, past, limit, "working"],
    ["only an old write", past, undefined, undefined, "quiet"],
    ["only an old state", undefined, past, undefined, "quiet"],
    ["only an old now line", undefined, undefined, past, "quiet"],
    ["unreadable beside old", "soon", past, {}, "quiet"],
    ["unreadable beside fresh", "soon", 5, limit, "working"],
    ["none", undefined, undefined, undefined, "working"],
    ["none readable", "soon", 12, {}, "working"],
  ];
  for (const [name, updatedAt, since, heard, expected] of cases) {
    const value = {
      updatedAt,
      derivedState: { state: "working", since },
      derivedNow: { text: DOING, at: heard },
    };
    assert.strictEqual(stateOf(value), expected, name);
  }
});

test("a session was last heard of at the latest of its times that can be read", () => {
  const [early, middle, late] = [8, 9, 10].map((hour) =>
    new Date(Date.UTC(2026, 2, 1, hour)).toISOString(),
  );
  const cases: [string, unknown, unknown, unknown, string][] = [
    ["its last write", late, early, middle, late],
    ["the start of its state", early, late, middle, late],
    ["what it did last", early, middle, late, late],
    ["unreadable beside readable", "soon", early, {}, early],
    ["none", undefined, undefined, undefined, ""],
    ["none readable", "soon", 12, {}, ""],
  ];
  for (const [name, updatedAt, since, at, expected] of cases) {
    const value = {
      updatedAt,
      derivedState: { state: "working", since },
      derivedNow: { text: DOING, at },
    };
    assert.strictEqual(show(value).heard, expected, name);
    assert.strictEqual(show(value, { ended: true }).heard, expected, name);
  }
});

test("the count is given beside every state and does not change it", () => {
  for (const [state, [value, own]] of Object.entries(EXAMPLES)) {
    const result = show(value, { ...own, count: 3 });
    assert.strictEqual(result.state, state);
    assert.strictEqual(result.count, 3, state);
  }
  assert.strictEqual(show(session("working")).count, 0);
});

test("reports to read alone do not make a session wait for the user", () => {
  const reports = { needsYou: 0, count: 2, toRead: 2 };
  for (const [value, expected] of [
    [session("your_turn"), "your_turn"],
    [session("your_turn", FINISHED), "finished"],
    [session("working"), "working"],
  ] as const) {
    const { state, count, toRead } = show(value, reports);
    assert.deepStrictEqual(
      { state, count, toRead },
      { state: expected, count: 2, toRead: 2 },
    );
  }
});

test("each trouble has its text and tone, and the first that applies is shown", () => {
  const failed: Partial<StateFacts> = { ending: "failed" };
  const cases: [string, boolean, Partial<StateFacts>, Trouble | null][] = [
    ["nothing", false, {}, null],
    ["unreadable", true, {}, UNREADABLE_SIGN],
    ["bad", false, { deliveries: [BAD_DELIVERY] }, BAD_SIGN],
    ["warn", false, { deliveries: [WARN_DELIVERY] }, WARN_SIGN],
    ["failed ending", false, failed, FAILED_SIGN],
    ["good", false, { deliveries: [GOOD_DELIVERY] }, null],
    ["unreadable, bad", true, { deliveries: [BAD_DELIVERY] }, UNREADABLE_SIGN],
    [
      "unreadable, warn",
      true,
      { deliveries: [WARN_DELIVERY] },
      UNREADABLE_SIGN,
    ],
    ["unreadable, failed ending", true, failed, UNREADABLE_SIGN],
    [
      "good, warn, bad",
      false,
      { deliveries: [GOOD_DELIVERY, WARN_DELIVERY, BAD_DELIVERY] },
      BAD_SIGN,
    ],
    [
      "bad, failed ending",
      false,
      { ...failed, deliveries: [BAD_DELIVERY] },
      BAD_SIGN,
    ],
    [
      "warn, failed ending",
      false,
      { ...failed, deliveries: [WARN_DELIVERY] },
      WARN_SIGN,
    ],
    [
      "good, failed ending",
      false,
      { ...failed, deliveries: [GOOD_DELIVERY] },
      FAILED_SIGN,
    ],
    ["ending tried again", false, { ending: "ending" }, null],
    [
      "bad while ending",
      false,
      { ending: "ending", deliveries: [BAD_DELIVERY] },
      BAD_SIGN,
    ],
  ];
  for (const [name, unreadable, overrides, expected] of cases) {
    const own = unreadable ? { unreadable: "not JSON" } : {};
    const { trouble } = show(session("working", own), overrides);
    assert.deepStrictEqual(trouble, expected, name);
  }
});

test("of an ended session only an unreadable board is a trouble", () => {
  const all: Partial<StateFacts> = {
    ended: true,
    ending: "failed",
    deliveries: [BAD_DELIVERY, WARN_DELIVERY],
  };
  assert.strictEqual(show(session("working"), all).trouble, null);
  assert.deepStrictEqual(
    show(session("working", { unreadable: "not JSON" }), all).trouble,
    UNREADABLE_SIGN,
  );
});

test("a failed ending changes nothing but the trouble", () => {
  for (const [state, [value, own]] of Object.entries(EXAMPLES)) {
    if (state === "ended" || state === "ending") continue;
    const failed = show(value, { ...own, ending: "failed" });
    assert.deepStrictEqual(failed.trouble, FAILED_SIGN, state);
    assert.deepStrictEqual({ ...failed, trouble: null }, show(value, own));
  }
});

test("each state has its time and the result of finished work, and none says what Claude does", () => {
  const told = {
    derivedNow: { text: DOING, at: SINCE },
  };
  const done = { ...told, ...FINISHED };
  const ending: Partial<StateFacts> = { ending: "ending" };
  const cases: [StateName, Fields, Partial<StateFacts>, string, string][] = [
    ["ended", session("your_turn", done), { ended: true }, "", OUTCOME],
    ["ended", session("working", done), { ended: true }, "", OUTCOME],
    ["ended", session("working", told), { ended: true }, "", ""],
    ["ending", session("working", told), ending, "", ""],
    ["ending", session("blocked", told), ending, "", ""],
    ["ending", session("your_turn", told), ending, "", ""],
    ["ending", session("your_turn", done), ending, "", OUTCOME],
    ["ending", session("your_turn", { ...told, ...ERROR }), ending, "", ""],
    ["starting", STARTING, {}, "", ""],
    ["blocked", session("blocked", told), {}, SINCE, ""],
    ["quiet", session("working", told), { now: NOW + 60 * MINUTE }, SINCE, ""],
    ["working", session("working", told), {}, SINCE, ""],
    ["working", session("working", done), {}, SINCE, ""],
    ["waiting", session("your_turn", told), { needsYou: 1 }, SINCE, ""],
    ["waiting", session("your_turn", done), { needsYou: 1 }, SINCE, OUTCOME],
    ["finished", session("your_turn", done), {}, SINCE, OUTCOME],
    ["error", session("your_turn", { ...told, ...ERROR }), {}, SINCE, ""],
    [
      "error",
      session("your_turn", { ...told, ...ERROR }),
      { needsYou: 1 },
      SINCE,
      "",
    ],
    ["error", session("your_turn", { ...done, ...ERROR }), {}, SINCE, OUTCOME],
    ["your_turn", session("your_turn", told), {}, SINCE, ""],
    ["none", { ...done, derivedState: null }, {}, "", OUTCOME],
    ["none", session("paused", told), {}, "", ""],
  ];
  assert.deepStrictEqual(
    [...new Set(cases.map(([state]) => state))],
    Object.keys(EXAMPLES),
  );
  cases.forEach(([state, value, own, since, outcome], index) => {
    const given = show(value, own);
    assert.deepStrictEqual(
      [given.state, given.since, given.result],
      [state, since, outcome],
      `${state}, case ${index}`,
    );
    assert.ok(!JSON.stringify(given).includes(DOING), `${state}, ${index}`);
  });
});

test("the last message of a session is not among what is shown of it", () => {
  const said = show(
    session("your_turn", { excerpt: "Words of the last message" }),
  );

  assert.strictEqual(said.state, "your_turn");
  assert.ok(!JSON.stringify(said).includes("Words of the last message"));
});

test("a state, now and goal in the session's own words change nothing", () => {
  const own = { state: "done", now: "Own line", goal: "Own goal" };
  for (const state of ["blocked", "working", "your_turn"]) {
    assert.deepStrictEqual(
      show(session(state, own)),
      show(session(state)),
      state,
    );
  }
});

test("a session without a derived state the page knows is in none", () => {
  const unknown = [
    undefined,
    null,
    "working",
    5,
    [],
    {},
    { state: "paused" },
    { state: "constructor" },
    { state: ["working"] },
  ];
  for (const derivedState of unknown) {
    const result = stateOf({ id: "s", derivedState }, { needsYou: 1 });
    assert.strictEqual(result, "none", JSON.stringify(derivedState));
  }
});

test("a malformed session is in none, or ended", () => {
  for (const value of [undefined, null, "s", 5, true, []]) {
    assert.deepStrictEqual(show(value), show({}), String(value));
    assert.strictEqual(stateOf(value, { ended: true }), "ended");
  }
});

test("a malformed field reads as absent", () => {
  const fields: [string, string][] = [
    ["updatedAt", "working"],
    ["derivedNow", "working"],
    ["finishedAt", "your_turn"],
    ["starting", "your_turn"],
    ["unreadable", "your_turn"],
  ];
  for (const [field, state] of fields) {
    for (const value of [null, 0, 5, {}, ["words"]]) {
      assert.deepStrictEqual(
        show(session(state, { [field]: value })),
        show(session(state, { [field]: undefined })),
        `${field}: ${JSON.stringify(value)}`,
      );
    }
  }
  for (const value of [undefined, null, 5, {}, ["words"]]) {
    const name = JSON.stringify(value);
    const done = session("your_turn", { ...FINISHED, finishedNote: value });
    assert.strictEqual(show(done).state, "finished", name);
    assert.strictEqual(show(done).result, "", name);
    const working = session("working", {
      derived: { since: value },
      derivedNow: { text: value, at: value },
    });
    assert.strictEqual(show(working).state, "working", name);
    assert.strictEqual(show(working).since, "", name);
    assert.strictEqual(show(working).result, "", name);
    const reason = session("your_turn", { derived: { reason: value } });
    assert.strictEqual(show(reason).state, "your_turn", name);
  }
});
