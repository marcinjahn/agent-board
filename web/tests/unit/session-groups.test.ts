import assert from "node:assert";
import { test } from "vitest";

import { sessionRow } from "../../src/rules/session-groups.ts";
import type { SessionRow } from "../../src/rules/session-groups.ts";
import { shown } from "../../src/rules/session-state.ts";
import type { StateFacts, StateName } from "../../src/rules/session-state.ts";

const SINCE = "2026-01-01T10:00:00Z";
const UPDATED = "2026-01-01T10:05:00Z";
const NOW = Date.parse("2026-01-01T10:06:00Z");
const MUCH_LATER = Date.parse("2026-01-01T12:00:00Z");

type Fields = Record<string, unknown>;

function derived(state: string, fields: Fields = {}, reason = ""): Fields {
  return { derivedState: { state, since: SINCE, reason }, ...fields };
}

/* The row of a session with these fields, as the page takes it from the state it shows. */
function rowOf(fields: Fields, facts: Partial<StateFacts> = {}): SessionRow {
  const state = shown(
    { id: "s", updatedAt: UPDATED, ...fields },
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
  return sessionRow({
    ...state,
    unreadable: "unreadable" in fields,
    updatedAt: UPDATED,
  });
}

const SQUARE = { drawing: "block", tone: "needs" } as const;
const DOT = { drawing: "disc", tone: "accent" } as const;
const CHECK = { drawing: "check", tone: "good" } as const;
const RING = { drawing: "small-ring", tone: "idle" } as const;
const PALE_RING = { drawing: "small-ring", tone: "faint" } as const;

const STATES: Record<
  StateName,
  { given: [Fields, Partial<StateFacts>?]; row: SessionRow }
> = {
  waiting: {
    given: [derived("your_turn"), { needsYou: 2, count: 2 }],
    row: {
      group: "waiting",
      mark: SQUARE,
      words: "2 need you",
      time: SINCE,
    },
  },
  blocked: {
    given: [derived("blocked")],
    row: {
      group: "waiting",
      mark: SQUARE,
      words: "Blocked in the terminal",
      time: SINCE,
    },
  },
  error: {
    given: [derived("your_turn", {}, "error")],
    row: {
      group: "waiting",
      mark: SQUARE,
      words: "Stopped on an error",
      time: SINCE,
    },
  },
  working: {
    given: [derived("working")],
    row: {
      group: "running",
      mark: DOT,
      words: "Claude is working",
      time: SINCE,
    },
  },
  quiet: {
    given: [derived("working"), { now: MUCH_LATER }],
    row: {
      group: "running",
      mark: DOT,
      words: "Working, no word for 30 min",
      time: SINCE,
    },
  },
  starting: {
    given: [{ starting: true }],
    row: { group: "running", mark: DOT, words: "Starting", time: "" },
  },
  ending: {
    given: [derived("working"), { ending: "ending" }],
    row: { group: "running", mark: DOT, words: "Ending…", time: "" },
  },
  finished: {
    given: [derived("your_turn", { finishedAt: UPDATED })],
    row: { group: "running", mark: CHECK, words: "Finished", time: SINCE },
  },
  your_turn: {
    given: [derived("your_turn")],
    row: { group: "running", mark: RING, words: "Your turn", time: SINCE },
  },
  none: {
    given: [{}],
    row: { group: "running", mark: RING, words: "Idle", time: UPDATED },
  },
  ended: {
    given: [derived("your_turn"), { ended: true }],
    row: { group: "ended", mark: PALE_RING, words: "Ended", time: UPDATED },
  },
};

test.each(Object.entries(STATES))(
  "a session in the state %s has its group, mark, words and time",
  (_, { given: [fields, facts], row }) => {
    assert.deepStrictEqual(rowOf(fields, facts), row);
  },
);

test("a session whose board cannot be read waits for the user, unless it has ended", () => {
  const unreadable = { unreadable: "broken" };
  const words = "This board could not be read";
  assert.deepStrictEqual(rowOf(unreadable), {
    group: "waiting",
    mark: SQUARE,
    words,
    time: UPDATED,
  });
  assert.deepStrictEqual(rowOf(unreadable, { ended: true }), {
    group: "ended",
    mark: PALE_RING,
    words,
    time: UPDATED,
  });
});

test("another trouble is said in place of the state and leaves the group as it is", () => {
  const { group, words } = rowOf(derived("working"), { ending: "failed" });
  assert.deepStrictEqual([group, words], ["running", "Could not be ended"]);
});

test.each<[string, Fields, Partial<StateFacts>, string]>([
  [
    "a working one",
    derived("working"),
    { needsYou: 4, count: 6, toRead: 2 },
    "4 need you, 2 to read · Claude is working",
  ],
  [
    "a finished one",
    derived("your_turn", { finishedAt: UPDATED }),
    { count: 1, toRead: 1 },
    "1 to read · Finished",
  ],
  [
    "one that waits for the answer",
    derived("your_turn"),
    { needsYou: 1, count: 1 },
    "1 needs you",
  ],
  ["an idle one", {}, { count: 3, toRead: 3 }, "3 to read"],
])(
  "%s with a count waits for the user and says first what for",
  (_, fields, facts, words) => {
    const row = rowOf(fields, facts);
    assert.deepStrictEqual([row.group, row.words], ["waiting", words]);
  },
);

test("an ended session stays among the ended ones with what it still has for the user", () => {
  const row = rowOf({}, { ended: true, count: 2, toRead: 1 });
  assert.deepStrictEqual(
    [row.group, row.words],
    ["ended", "1 needs you, 1 to read"],
  );
});
