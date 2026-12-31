import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import { partWords } from "../../src/rules/line-parts.ts";
import type { LinePart } from "../../src/rules/line-parts.ts";
import { shown } from "../../src/rules/session-state.ts";
import type {
  ShownState,
  StateFacts,
  StateName,
} from "../../src/rules/session-state.ts";
import {
  barPart,
  headerParts,
  partsWithoutRunningTimes,
  rowStateParts,
} from "../../src/rules/state-parts.ts";

const NOW = Date.parse("2026-01-05T12:00:00Z");
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

const before = (ms: number) => new Date(NOW - ms).toISOString();

type Fields = Record<string, unknown>;

/* A state that began `ms` ago. */
const derived = (state: string, ms: number, more: Fields = {}): Fields => ({
  derivedState: { state, since: before(ms), ...more },
});

function stateOf(fields: Fields, facts: Partial<StateFacts> = {}): ShownState {
  return shown(
    { id: "s", ...fields },
    {
      ended: false,
      ending: null,
      over: false,
      needsYou: 0,
      count: 0,
      toRead: 0,
      deliveries: [],
      now: NOW,
      ...facts,
    },
  );
}

/* With plain spaces, as they are read. */
const said = (parts: LinePart[]) =>
  parts.map((part) => partWords(part, Date.now()).replaceAll("\u00a0", " "));

beforeEach(() => {
  vi.useFakeTimers({ now: NOW });
});
afterEach(() => vi.useRealTimers());

type Case = {
  given: ShownState;
  row: string[];
  header: string[];
  bar: string;
};

const CASES: Record<StateName, Case> = {
  working: {
    given: stateOf({
      ...derived("working", 13 * HOUR),
      updatedAt: before(MINUTE),
    }),
    row: ["Working for 13 h"],
    header: ["Claude is working for 13 h"],
    bar: "Claude is working",
  },
  /* Heard of after the state began, so the two times differ. */
  quiet: {
    given: stateOf({
      ...derived("working", 13 * HOUR),
      updatedAt: before(2 * HOUR),
      derivedNow: { text: "Sorting the cards", at: before(47 * MINUTE) },
    }),
    row: ["No word for 47 min"],
    header: ["Working, no word for 47 min"],
    bar: "Working, no word for 47 min",
  },
  blocked: {
    given: stateOf(derived("blocked", 6 * MINUTE)),
    row: ["Blocked in the terminal for 6 min"],
    header: ["Blocked in the terminal for 6 min"],
    bar: "Blocked in the terminal",
  },
  waiting: {
    given: stateOf(derived("your_turn", 4 * MINUTE), { needsYou: 1, count: 1 }),
    row: ["waiting for 4 min"],
    header: ["Waiting for you", "for 4 min"],
    bar: "Waiting for you",
  },
  finished: {
    given: stateOf({
      ...derived("your_turn", 6 * MINUTE),
      finishedAt: before(6 * MINUTE),
    }),
    row: ["Finished", "finished 6 min ago"],
    header: ["Finished", "finished 6 min ago"],
    bar: "Finished",
  },
  error: {
    given: stateOf(derived("your_turn", 6 * MINUTE, { reason: "error" })),
    row: ["Stopped on an error", "stopped 6 min ago"],
    header: [
      "Your turn: the last turn stopped on an error",
      "stopped 6 min ago",
    ],
    bar: "Stopped on an error",
  },
  your_turn: {
    given: stateOf(derived("your_turn", 2 * HOUR)),
    row: ["Your turn for 2 h"],
    header: ["Your turn for 2 h"],
    bar: "Your turn",
  },
  none: {
    given: stateOf({ updatedAt: before(3 * DAY) }),
    row: ["Idle", "last active 3 d ago"],
    header: ["Idle", "last active 3 d ago"],
    bar: "Idle",
  },
  ended: {
    given: stateOf(
      { ...derived("your_turn", 2 * DAY), updatedAt: before(4 * DAY) },
      { ended: true },
    ),
    row: ["Ended", "last active 2 d ago"],
    header: ["Session ended", "last active 2 d ago"],
    bar: "Ended",
  },
  starting: {
    given: stateOf({ starting: true, updatedAt: before(HOUR) }),
    row: ["Starting"],
    header: ["Starting"],
    bar: "Starting",
  },
  ending: {
    given: stateOf(derived("working", HOUR), { ending: "ending" }),
    row: ["Ending…"],
    header: ["Ending…"],
    bar: "Ending…",
  },
};

test.each(Object.entries(CASES))(
  "the state %s has its time in the row, in the header and in the bar",
  (state, { given, row, header, bar }) => {
    assert.strictEqual(given.state, state);
    assert.deepStrictEqual(said(rowStateParts(given, false)), row);
    assert.deepStrictEqual(said(headerParts(given)), header);
    assert.deepStrictEqual(said([barPart(given)]), [bar]);
  },
);

test("without its running times a state is said in its words alone", () => {
  const words: Record<StateName, string> = {
    working: "Claude is working",
    quiet: "Working, no word",
    blocked: "Blocked in the terminal",
    waiting: "Waiting for you",
    finished: "Finished",
    error: "Your turn: the last turn stopped on an error",
    your_turn: "Your turn",
    none: "Idle",
    ended: "Session ended",
    starting: "Starting",
    ending: "Ending…",
  };
  for (const [state, { given }] of Object.entries(CASES))
    assert.deepStrictEqual(
      partsWithoutRunningTimes(headerParts(given)),
      [{ text: words[state as StateName] }],
      state,
    );
});

test("a time of day among the words is no running time", () => {
  assert.deepStrictEqual(
    partsWithoutRunningTimes([
      { text: "Paused since 14:03" },
      { text: "2 background tasks still run", tone: "warn" },
    ]),
    [
      { text: "Paused since 14:03" },
      { text: "2 background tasks still run", tone: "warn" },
    ],
  );
});

test("a stop on an error of a known kind says it in the row, the header and the bar", () => {
  const given = stateOf(
    derived("your_turn", 6 * MINUTE, {
      reason: "error",
      errorKind: "server_error",
    }),
  );
  const words = "Stopped on an error: the API had an error or was overloaded";
  assert.deepStrictEqual(said(rowStateParts(given, false)), [
    words,
    "stopped 6 min ago",
  ]);
  assert.deepStrictEqual(said(headerParts(given)), [
    "Your turn: the last turn stopped on an error: the API had an error or was overloaded",
    "stopped 6 min ago",
  ]);
  assert.deepStrictEqual(said([barPart(given)]), [words]);
});

test("beside an initiative a row leaves out only for how long Claude works", () => {
  for (const [state, { given, row }] of Object.entries(CASES))
    assert.deepStrictEqual(
      said(rowStateParts(given, true)),
      state === "working" ? ["Working"] : row,
      state,
    );
});

test("a time that is missing or cannot be read is left out and the words stay", () => {
  for (const since of [undefined, "soon"]) {
    const given = (state: string, more: Fields = {}, facts = {}) =>
      stateOf({ derivedState: { state, since }, ...more }, facts);
    const cases: [ShownState, string[]][] = [
      [given("working"), ["Working"]],
      [given("blocked"), ["Blocked in the terminal"]],
      [given("your_turn", {}, { needsYou: 1 }), ["waiting"]],
      [given("your_turn", { finishedAt: before(HOUR) }), ["Finished"]],
      [
        stateOf({
          derivedState: { state: "your_turn", since, reason: "error" },
        }),
        ["Stopped on an error"],
      ],
      [given("your_turn"), ["Your turn"]],
      [given("unknown"), ["Idle"]],
      [given("your_turn", {}, { ended: true }), ["Ended"]],
    ];
    for (const [state, row] of cases)
      assert.deepStrictEqual(said(rowStateParts(state, false)), row);
  }
});

test("what happened within the last minute happened just now", () => {
  const finished = stateOf({
    ...derived("your_turn", 1000),
    finishedAt: before(1000),
  });
  const stopped = stateOf(derived("your_turn", 1000, { reason: "error" }));
  assert.deepStrictEqual(said(rowStateParts(finished, false)), [
    "Finished",
    "finished just now",
  ]);
  assert.deepStrictEqual(said(rowStateParts(stopped, false)), [
    "Stopped on an error",
    "stopped just now",
  ]);
});

test("a state in its first minute has no time yet", () => {
  const given = stateOf(derived("working", MINUTE - 1000));
  assert.deepStrictEqual(said(rowStateParts(given, false)), ["Working"]);
  assert.deepStrictEqual(said(headerParts(given)), ["Claude is working"]);
});
