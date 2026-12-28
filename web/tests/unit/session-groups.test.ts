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
      stateAfter: "",
      time: SINCE,
    },
  },
  blocked: {
    given: [derived("blocked")],
    row: {
      group: "waiting",
      mark: SQUARE,
      words: "Blocked in the terminal",
      stateAfter: "",
      time: SINCE,
    },
  },
  error: {
    given: [derived("your_turn", {}, "error")],
    row: {
      group: "waiting",
      mark: SQUARE,
      words: "Stopped on an error",
      stateAfter: "",
      time: SINCE,
    },
  },
  working: {
    given: [derived("working")],
    row: {
      group: "running",
      mark: DOT,
      words: "Claude is working",
      stateAfter: "",
      time: SINCE,
    },
  },
  quiet: {
    given: [derived("working"), { now: MUCH_LATER }],
    row: {
      group: "running",
      mark: DOT,
      words: "Working, no word for 30 min",
      stateAfter: "",
      time: SINCE,
    },
  },
  starting: {
    given: [{ starting: true }],
    row: {
      group: "running",
      mark: DOT,
      words: "Starting",
      stateAfter: "",
      time: "",
    },
  },
  ending: {
    given: [derived("working"), { ending: "ending" }],
    row: {
      group: "running",
      mark: DOT,
      words: "Ending…",
      stateAfter: "",
      time: "",
    },
  },
  finished: {
    given: [derived("your_turn", { finishedAt: UPDATED })],
    row: {
      group: "running",
      mark: CHECK,
      words: "Finished",
      stateAfter: "",
      time: SINCE,
    },
  },
  your_turn: {
    given: [derived("your_turn")],
    row: {
      group: "running",
      mark: RING,
      words: "Your turn",
      stateAfter: "",
      time: SINCE,
    },
  },
  none: {
    given: [{}],
    row: {
      group: "running",
      mark: RING,
      words: "Idle",
      stateAfter: "",
      time: UPDATED,
    },
  },
  ended: {
    given: [derived("your_turn"), { ended: true }],
    row: {
      group: "ended",
      mark: PALE_RING,
      words: "Ended",
      stateAfter: "",
      time: UPDATED,
    },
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
    stateAfter: "",
    time: UPDATED,
  });
  assert.deepStrictEqual(rowOf(unreadable, { ended: true }), {
    group: "ended",
    mark: PALE_RING,
    words,
    stateAfter: "",
    time: UPDATED,
  });
});

test("another trouble is said in place of the state and leaves the group as it is", () => {
  const { group, words, stateAfter } = rowOf(derived("working"), {
    ending: "failed",
  });
  assert.deepStrictEqual(
    [group, words, stateAfter],
    ["running", "Could not be ended", ""],
  );
});

test.each<[string, Fields, Partial<StateFacts>, string, string]>([
  [
    "a working one",
    derived("working"),
    { needsYou: 4, count: 6, toRead: 2 },
    "4 need you, 2 to read",
    "Claude is working",
  ],
  [
    "one that waits for the answer",
    derived("your_turn"),
    { needsYou: 1, count: 1 },
    "1 needs you",
    "",
  ],
  [
    "a working one with an open dialog alone",
    derived("working"),
    { needsYou: 0, count: 1, toRead: 0 },
    "1 needs you",
    "Claude is working",
  ],
])(
  "%s with a count waits for the user and says first what for",
  (_, fields, facts, words, stateAfter) => {
    const row = rowOf(fields, facts);
    assert.deepStrictEqual(
      [row.group, row.words, row.stateAfter],
      ["waiting", words, stateAfter],
    );
  },
);

test.each<[string, Fields, number, SessionRow["mark"], string, string]>([
  [
    "a working one",
    derived("working"),
    1,
    DOT,
    "1 to read",
    "Claude is working",
  ],
  [
    "a finished one",
    derived("your_turn", { finishedAt: UPDATED }),
    1,
    CHECK,
    "1 to read",
    "Finished",
  ],
  ["an idle one", {}, 3, RING, "3 to read", "Idle"],
  [
    "one where it is the user's turn",
    derived("your_turn"),
    1,
    RING,
    "1 to read",
    "Your turn",
  ],
])(
  "%s with reports alone does not wait for the user and says how many there are",
  (_, fields, toRead, mark, words, stateAfter) => {
    const row = rowOf(fields, { count: toRead, toRead });
    assert.deepStrictEqual(
      [row.group, row.mark, row.words, row.stateAfter],
      ["running", mark, words, stateAfter],
    );
  },
);

test.each<[string, Fields]>([
  ["a blocked one", derived("blocked")],
  ["one stopped on an error", derived("your_turn", {}, "error")],
  ["one whose board cannot be read", { unreadable: "broken" }],
])("%s waits for the user also with reports alone", (_, fields) => {
  const { group, mark } = rowOf(fields, { count: 1, toRead: 1 });
  assert.deepStrictEqual([group, mark], ["waiting", SQUARE]);
});

test("an ended session stays among the ended ones with what it still has for the user", () => {
  const row = rowOf({}, { ended: true, count: 2, toRead: 1 });
  assert.deepStrictEqual(
    [row.group, row.words, row.stateAfter],
    ["ended", "1 needs you, 1 to read", ""],
  );
});
