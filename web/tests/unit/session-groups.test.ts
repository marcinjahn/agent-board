import assert from "node:assert";
import { afterEach, test, vi } from "vitest";

import type { InitiativeSummary, PhaseGroups } from "../../src/payloads.ts";
import { partWords } from "../../src/rules/line-parts.ts";
import { sessionRow } from "../../src/rules/session-groups.ts";
import type { SessionRow } from "../../src/rules/session-groups.ts";
import { shown } from "../../src/rules/session-state.ts";
import type { StateFacts, StateName } from "../../src/rules/session-state.ts";

const SINCE = "2026-01-01T10:00:00Z";
const UPDATED = "2026-01-01T10:05:00.000Z";
const NOW = Date.parse("2026-01-01T10:06:00Z");
const MUCH_LATER = Date.parse("2026-01-01T12:00:00Z");

afterEach(() => vi.useRealTimers());

type Fields = Record<string, unknown>;

function derived(state: string, fields: Fields = {}, reason = ""): Fields {
  return { derivedState: { state, since: SINCE, reason }, ...fields };
}

/* The row of a session with these fields, as the page takes it from the state it shows. */
function rowOf(
  fields: Fields,
  facts: Partial<StateFacts> = {},
  initiative?: InitiativeSummary,
): SessionRow {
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
    initiative,
    session: { live: !facts.ended, ...fields },
  });
}

const textsOf = (row: SessionRow) => row.parts.map((part) => part.text);

const SQUARE = { drawing: "block", tone: "needs" } as const;
const DOT = { drawing: "disc", tone: "accent" } as const;
const WORKING = { ...DOT, working: true } as const;
const CHECK = { drawing: "check", tone: "good" } as const;
const RING = { drawing: "small-ring", tone: "idle" } as const;
const PALE_RING = { drawing: "small-ring", tone: "faint" } as const;

/* `railMark` is given only where the rail's mark is not the row's. */
type ExpectedRow = Omit<SessionRow, "railMark"> &
  Partial<Pick<SessionRow, "railMark">>;

const STATES: Record<
  StateName,
  { given: [Fields, Partial<StateFacts>?]; row: ExpectedRow }
> = {
  waiting: {
    given: [derived("your_turn"), { needsYou: 2, count: 2 }],
    row: {
      group: "waiting",
      mark: RING,
      railMark: SQUARE,
      parts: [{ text: "2 need you" }, { text: "waiting", since: SINCE }],
      words: ["2 need you", "waiting"],
    },
  },
  blocked: {
    given: [derived("blocked")],
    row: {
      group: "waiting",
      mark: SQUARE,
      parts: [{ text: "Blocked in the terminal", since: SINCE }],
      words: ["Blocked in the terminal"],
    },
  },
  error: {
    given: [derived("your_turn", {}, "error")],
    row: {
      group: "waiting",
      mark: SQUARE,
      parts: [{ text: "Stopped on an error" }, { text: "stopped", at: SINCE }],
      words: ["Stopped on an error"],
    },
  },
  working: {
    given: [derived("working")],
    row: {
      group: "running",
      mark: WORKING,
      parts: [{ text: "Working", since: SINCE }],
      words: ["Working"],
    },
  },
  quiet: {
    given: [derived("working"), { now: MUCH_LATER }],
    row: {
      group: "running",
      mark: DOT,
      parts: [{ text: "No word", since: UPDATED }],
      words: ["No word"],
    },
  },
  starting: {
    given: [{ starting: true }],
    row: {
      group: "running",
      mark: DOT,
      parts: [{ text: "Starting" }],
      words: ["Starting"],
    },
  },
  ending: {
    given: [derived("working"), { ending: "ending" }],
    row: {
      group: "running",
      mark: DOT,
      parts: [{ text: "Ending…" }],
      words: ["Ending…"],
    },
  },
  finished: {
    given: [derived("your_turn", { finishedAt: UPDATED })],
    row: {
      group: "running",
      mark: CHECK,
      parts: [{ text: "Finished" }, { text: "finished", at: SINCE }],
      words: ["Finished"],
    },
  },
  your_turn: {
    given: [derived("your_turn")],
    row: {
      group: "running",
      mark: RING,
      parts: [{ text: "Your turn", since: SINCE }],
      words: ["Your turn"],
    },
  },
  none: {
    given: [{}],
    row: {
      group: "running",
      mark: RING,
      parts: [{ text: "Idle" }, { text: "last active", at: UPDATED }],
      words: ["Idle"],
    },
  },
  ended: {
    given: [derived("your_turn"), { ended: true }],
    row: {
      group: "ended",
      mark: PALE_RING,
      parts: [{ text: "Ended" }, { text: "last active", at: UPDATED }],
      words: ["Ended"],
    },
  },
};

test.each(Object.entries(STATES))(
  "a session in the state %s has its group, mark, words and time",
  (_, { given: [fields, facts], row }) => {
    assert.deepStrictEqual(rowOf(fields, facts), {
      railMark: row.mark,
      ...row,
    });
  },
);

test("a session whose board cannot be read waits for the user, unless it has ended", () => {
  const unreadable = { unreadable: "broken" };
  const text = "This board could not be read";
  assert.deepStrictEqual(rowOf(unreadable), {
    group: "waiting",
    mark: SQUARE,
    railMark: SQUARE,
    parts: [{ text }],
    words: [text],
  });
  assert.deepStrictEqual(rowOf(unreadable, { ended: true }), {
    group: "ended",
    mark: PALE_RING,
    railMark: PALE_RING,
    parts: [{ text }],
    words: [text],
  });
});

test("another trouble is said in place of the state and leaves the group as it is", () => {
  const { group, parts, words } = rowOf(derived("working"), {
    ending: "failed",
  });
  assert.deepStrictEqual(
    [group, parts, words],
    ["running", [{ text: "Could not be ended" }], ["Could not be ended"]],
  );
});

test.each<[string, Fields, Partial<StateFacts>, string[]]>([
  [
    "a working one",
    derived("working"),
    { needsYou: 4, count: 6, toRead: 2 },
    ["4 need you, 2 to read", "Working"],
  ],
  [
    "one that waits for the answer",
    derived("your_turn"),
    { needsYou: 1, count: 1 },
    ["1 needs you", "waiting"],
  ],
  [
    "a working one with an open dialog alone",
    derived("working"),
    { needsYou: 0, count: 1, toRead: 0 },
    ["1 needs you", "Working"],
  ],
])(
  "%s with a count waits for the user and says first what for",
  (_, fields, facts, words) => {
    const row = rowOf(fields, facts);
    assert.strictEqual(row.group, "waiting");
    assert.deepStrictEqual(row.words, words);
    assert.deepStrictEqual(textsOf(row), words);
  },
);

test.each<[string, Fields, number, SessionRow["mark"], string[], string[]]>([
  [
    "a working one",
    derived("working"),
    1,
    WORKING,
    ["1 to read", "Working"],
    ["1 to read", "Working"],
  ],
  [
    "a finished one",
    derived("your_turn", { finishedAt: UPDATED }),
    1,
    CHECK,
    ["1 to read", "Finished"],
    ["1 to read", "Finished", "finished"],
  ],
  [
    "an idle one",
    {},
    3,
    RING,
    ["3 to read", "Idle"],
    ["3 to read", "Idle", "last active"],
  ],
  [
    "one where it is the user's turn",
    derived("your_turn"),
    1,
    RING,
    ["1 to read", "Your turn"],
    ["1 to read", "Your turn"],
  ],
])(
  "%s with reports alone does not wait for the user and says how many there are",
  (_, fields, toRead, mark, words, texts) => {
    const row = rowOf(fields, { count: toRead, toRead });
    assert.deepStrictEqual(
      [row.group, row.mark, row.words, textsOf(row)],
      ["running", mark, words, texts],
    );
    assert.deepStrictEqual(row.railMark, mark);
  },
);

test.each<[string, Fields]>([
  ["a blocked one", derived("blocked")],
  ["one stopped on an error", derived("your_turn", {}, "error")],
  ["one whose board cannot be read", { unreadable: "broken" }],
])("%s waits for the user also with reports alone", (_, fields) => {
  const { group, mark, railMark } = rowOf(fields, { count: 1, toRead: 1 });
  assert.deepStrictEqual([group, mark, railMark], ["waiting", SQUARE, SQUARE]);
});

test("an ended session stays among the ended ones with what it still has for the user", () => {
  const row = rowOf({}, { ended: true, count: 2, toRead: 1 });
  const words = ["1 needs you, 1 to read"];
  assert.deepStrictEqual(
    [row.group, row.words, textsOf(row)],
    ["ended", words, words],
  );
});

const NO_PHASES: PhaseGroups = { waiting: 0, work: 0, next: 0, completed: 0 };

/* The summary of an initiative with phases in these groups. */
function summary(
  groups: Partial<PhaseGroups>,
  more: Partial<InitiativeSummary> = {},
): InitiativeSummary {
  const all = { ...NO_PHASES, ...groups };
  return {
    slug: "new-shelves",
    stamp: "1",
    total: all.waiting + all.work + all.next + all.completed,
    counts: {},
    groups: all,
    current: null,
    currentCount: 0,
    problem: null,
    ...more,
  };
}

test("the row of a session with an initiative ends with how far that is", () => {
  const initiative = summary({
    completed: 100,
    waiting: 1,
    work: 2,
    next: 16,
  });
  assert.deepStrictEqual(rowOf(derived("working"), {}, initiative).parts, [
    { text: "Working" },
    { text: "100 of 119 phases" },
    { text: "1 waits for you" },
    { text: "2 in work" },
  ]);
  const { parts, words } = rowOf(derived("blocked"), {}, initiative);
  assert.deepStrictEqual(parts.slice(0, 2), [
    { text: "Blocked in the terminal", since: SINCE },
    { text: "100 of 119 phases" },
  ]);
  assert.deepStrictEqual(words, ["Blocked in the terminal"]);
});

test("how far an initiative is leaves out the groups without a phase and counts in words", () => {
  const progress = (initiative: InitiativeSummary) =>
    textsOf(rowOf(derived("working"), {}, initiative)).slice(1);
  assert.deepStrictEqual(progress(summary({ completed: 3 })), [
    "3 of 3 phases",
  ]);
  assert.deepStrictEqual(progress(summary({ next: 1 })), ["0 of 1 phase"]);
  assert.deepStrictEqual(progress(summary({ waiting: 2, work: 1 })), [
    "0 of 3 phases",
    "2 wait for you",
    "1 in work",
  ]);
});

test("without the groups of its phases an initiative says only how many are completed", () => {
  const progress = (counts: Record<string, number>) =>
    textsOf(
      rowOf(
        derived("working"),
        {},
        summary({}, { groups: undefined, total: 7, counts }),
      ),
    ).slice(1);
  assert.deepStrictEqual(progress({ completed: 4, blocked: 1, planned: 2 }), [
    "4 of 7 phases",
  ]);
  assert.deepStrictEqual(progress({ planned: 7 }), ["0 of 7 phases"]);
});

test("nothing is said of an initiative without phases or with a plan that cannot be read", () => {
  const nothing = [
    summary({}),
    summary(
      { completed: 1, next: 1 },
      { problem: { reason: "not valid JSON", since: SINCE } },
    ),
  ];
  for (const initiative of nothing)
    assert.deepStrictEqual(
      textsOf(rowOf(derived("your_turn"), {}, initiative)),
      ["Your turn"],
    );
});

test("beside a count of the session's own a row leaves out how many phases wait", () => {
  const initiative = summary({ completed: 1, waiting: 1, work: 1 });
  const counted: Partial<StateFacts>[] = [
    { needsYou: 1, count: 1 },
    { count: 1, toRead: 1 },
  ];
  for (const facts of counted)
    assert.deepStrictEqual(
      textsOf(rowOf(derived("working"), facts, initiative)).slice(1),
      ["Working", "1 of 3 phases", "1 in work"],
    );
});

test("a trouble leaves the initiative unsaid", () => {
  const initiative = summary({ completed: 1, next: 1 });
  assert.deepStrictEqual(
    textsOf(rowOf(derived("working"), { ending: "failed" }, initiative)),
    ["Could not be ended"],
  );
});

const ASKED = "2026-01-01T10:01:00.000Z";
const PAUSED = "2026-01-01T10:02:00.000Z";
const RESUME_ASKED = "2026-01-01T10:03:00.000Z";
const BARS = { drawing: "pause", tone: "idle" } as const;

function pause(state: string, words: string, more: Fields = {}): Fields {
  return { pause: { state, forced: false, words, askedAt: ASKED, ...more } };
}

const IS_PAUSED = pause("paused", "Paused", { pausedAt: PAUSED });

test.each<[string, Fields, SessionRow["parts"]]>([
  [
    "pausing",
    pause("pausing", "Pausing…"),
    [{ text: "Pausing…", since: ASKED }],
  ],
  ["paused", IS_PAUSED, [{ text: "Paused", since: PAUSED }]],
  [
    "resuming",
    pause("resuming", "Resuming…", {
      pausedAt: PAUSED,
      resumeAskedAt: RESUME_ASKED,
    }),
    [{ text: "Resuming…", since: RESUME_ASKED }],
  ],
  [
    "with one background task",
    pause("paused", "Paused", { pausedAt: PAUSED, backgroundRunning: 1 }),
    [
      { text: "Paused", since: PAUSED },
      { text: "1 background task still runs" },
    ],
  ],
  [
    "with two background tasks",
    pause("paused", "Paused", { pausedAt: PAUSED, backgroundRunning: 2 }),
    [
      { text: "Paused", since: PAUSED },
      { text: "2 background tasks still run" },
    ],
  ],
])(
  "a live session that is %s stands in Paused with the server's words",
  (_, given, parts) => {
    const row = rowOf(derived("working", given));
    assert.deepStrictEqual(row, {
      group: "paused",
      mark: BARS,
      railMark: BARS,
      parts,
      words: parts.map(({ text }) => text),
      paused: true,
    });
  },
);

test("a paused session that is not running stands in Paused, not in Ended, and has no time", () => {
  assert.deepStrictEqual(
    rowOf(pause("paused", "Paused, not running"), { ended: true }),
    {
      group: "paused",
      mark: BARS,
      railMark: BARS,
      parts: [{ text: "Paused, not running" }],
      words: ["Paused, not running"],
      paused: true,
    },
  );
});

test("a paused session that waits for the user stays there and says that it is paused", () => {
  const deciding = rowOf(derived("your_turn", IS_PAUSED), {
    needsYou: 1,
    count: 1,
  });
  assert.deepStrictEqual(
    [deciding.group, deciding.mark, deciding.railMark, deciding.paused],
    ["waiting", RING, SQUARE, true],
  );
  assert.deepStrictEqual(textsOf(deciding), ["1 needs you", "Paused"]);

  const blocked = rowOf(derived("blocked", IS_PAUSED));
  assert.deepStrictEqual(
    [blocked.group, blocked.mark, blocked.railMark, blocked.paused],
    ["waiting", SQUARE, SQUARE, true],
  );
  assert.deepStrictEqual(textsOf(blocked), [
    ...textsOf(rowOf(derived("blocked"))),
    "Paused",
  ]);
});

test("a paused session that stopped on an error names the stop beside its count", () => {
  const stopped = derived("your_turn", IS_PAUSED, "error");
  const row = rowOf(stopped, { count: 1 });
  assert.deepStrictEqual(textsOf(row), [
    "1 needs you",
    "Stopped on an error",
    "stopped",
    "Paused",
  ]);
  assert.deepStrictEqual(row.words, [
    "1 needs you",
    "Stopped on an error",
    "Paused",
  ]);
});

const RESUMING = { resuming: { name: "shop", words: "Resuming…" } };
const FAILED = {
  resumeFailed: {
    reason: "the window did not open",
    words: "Could not be resumed: the window did not open",
  },
};

test.each<[string, Fields, string]>([
  ["is being resumed", RESUMING, "Resuming…"],
  ["could not be resumed", FAILED, FAILED.resumeFailed.words],
])(
  "a session that %s says so in place of its state, in the group it has",
  (_, given, words) => {
    const ended = rowOf(given, { ended: true });
    assert.strictEqual(ended.group, "ended");
    assert.deepStrictEqual(ended.parts, [{ text: words }]);

    const paused = rowOf(
      { ...pause("paused", "Paused, not running"), ...given },
      { ended: true },
    );
    assert.strictEqual(paused.group, "paused");
    assert.deepStrictEqual(paused.parts, [{ text: words }]);
  },
);

const BESIDE_COUNT: Record<StateName, SessionRow["mark"]> = {
  waiting: RING,
  blocked: RING,
  error: RING,
  working: WORKING,
  quiet: DOT,
  starting: DOT,
  ending: DOT,
  finished: CHECK,
  your_turn: RING,
  none: RING,
  ended: PALE_RING,
};

const COUNTED_CASES = Object.entries(BESIDE_COUNT) as [
  StateName,
  SessionRow["mark"],
][];

/* The row of a session in `state` whose count has more than reports. */
function countedRow(state: StateName, fields: Fields = {}): SessionRow {
  const [given, facts] = STATES[state].given;
  return rowOf({ ...given, ...fields }, { ...facts, count: 3 });
}

test.each(COUNTED_CASES)(
  "a session in the state %s with a count has the mark of what it does, and the rail's as before",
  (state, mark) => {
    const row = countedRow(state);
    assert.deepStrictEqual(
      [row.mark, row.railMark],
      [mark, state === "ended" ? PALE_RING : SQUARE],
    );
  },
);

test.each(COUNTED_CASES.filter(([state]) => state !== "ended"))(
  "a paused session in the state %s with a count has that mark too and says that it is paused",
  (state, mark) => {
    const row = countedRow(state, IS_PAUSED);
    assert.deepStrictEqual(
      [row.group, row.mark, row.railMark, row.paused],
      ["waiting", mark, SQUARE, true],
    );
    assert.ok(textsOf(row).includes("Paused"));
  },
);

test("a silenced session keeps its group and number, and nothing of its marks is amber", () => {
  const silenced = { silenced: { since: SINCE } };
  const quietSquare = { ...SQUARE, tone: "idle" };
  const facts = { needsYou: 2, count: 2 };
  const plain = rowOf(derived("your_turn"), facts);
  assert.deepStrictEqual(rowOf(derived("your_turn", silenced), facts), {
    ...plain,
    mark: RING,
    railMark: quietSquare,
    silenced: true,
  });

  const uncounted = rowOf(derived("blocked", silenced));
  assert.deepStrictEqual(
    [uncounted.mark, uncounted.railMark],
    [quietSquare, quietSquare],
  );
});

test("a row reads as one line in the order of what matters", () => {
  const read = (row: SessionRow) =>
    row.parts
      .map((part) => partWords(part, Date.now()))
      .join(" · ")
      .replaceAll("\u00a0", " ");
  vi.useFakeTimers({ now: Date.parse("2026-01-01T10:04:00Z") });
  assert.strictEqual(
    read(
      rowOf(
        derived("working"),
        {},
        summary({ completed: 100, work: 2, next: 17 }),
      ),
    ),
    "Working · 100 of 119 phases · 2 in work",
  );
  assert.strictEqual(
    read(
      rowOf(
        derived("your_turn"),
        { needsYou: 2, count: 2 },
        summary({ completed: 100, waiting: 2, next: 17 }),
      ),
    ),
    "2 need you · waiting for 4 min · 100 of 119 phases",
  );
  vi.setSystemTime(Date.parse("2026-01-03T10:05:00Z"));
  assert.strictEqual(
    read(rowOf({}, { ended: true })),
    "Ended · last active 2 d ago",
  );
});
