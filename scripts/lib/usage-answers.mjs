// Made-up answers of `GET /api/usage` and `GET /api/machine` for pictures of the page, so that no
// picture shows the figures of the computer it was taken on.

const GIB = 2 ** 30;
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const SAMPLE_MS = 5000;

const fromNow = (ms) => new Date(Date.now() + ms).toISOString();

const windowOf = (percent, leftMs) => ({ percent, resetsAt: fromNow(leftMs) });

function account(label, fiveHour, sevenDay, fields = {}) {
  return {
    label,
    status: "ok",
    ageSeconds: 40,
    active: false,
    fiveHour: windowOf(fiveHour, 2 * HOUR + 19 * MINUTE),
    sevenDay: windowOf(sevenDay, 71 * HOUR + 5 * MINUTE),
    ...fields,
  };
}

const inUse = (roseSecondsAgo) => ({ active: true, roseSecondsAgo });

export function usageOf(accounts) {
  return {
    enabled: true,
    state: "ok",
    intervalMinutes: 5,
    activeWithinMinutes: 20,
    warnAtPercent: 80,
    readSecondsAgo: 40,
    accounts,
  };
}

/** Subscriptions nearly used up or used up, by the window that makes them so. */
export const TINTED = {
  "five-hours": usageOf([
    account("north", 86, 38, inUse(30)),
    account("south", 12, 44),
  ]),
  week: usageOf([
    account("north", 30, 83, inUse(30)),
    account("south", 12, 44),
  ]),
  "used-up": usageOf([
    account("north", 100, 61, inUse(30)),
    account("south", 12, 44),
  ]),
  mixed: usageOf([
    account("north", 100, 85, inUse(30)),
    account("south", 82, 40),
  ]),
  /* The account that is used up is one the phone line only counts. */
  "left-out": usageOf([
    account("north", 30, 40, inUse(30)),
    account("south", 100, 44),
    account("harbour", 12, 8),
  ]),
  /* The account nearly used up, or used up, is one that the strip of a tablet only counts: two in
     use stand before it. */
  "hidden-orange": usageOf([
    account("north", 30, 40, inUse(30)),
    account("south", 12, 44, inUse(200)),
    account("harbour", 85, 8),
  ]),
  "hidden-red": usageOf([
    account("north", 30, 40, inUse(30)),
    account("south", 12, 44, inUse(200)),
    account("harbour", 100, 8),
  ]),
};

export const ONE_ACTIVE = usageOf([
  account("north", 100, 86, inUse(30)),
  account("south", 41, 57),
  account("harbour", 8, 12),
]);

export const TWO_ACCOUNTS = usageOf(ONE_ACTIVE.accounts.slice(0, 2));

export const TWO_ACTIVE = usageOf([
  account("north", 100, 86, inUse(30)),
  account("pier-two", 73, 64, inUse(200)),
  account("south", 41, 57),
  account("harbour", 8, 12),
]);

/** `count` accounts, two to four: the one in use is the furthest from a limit and the last. */
export const leastUsedActive = (count) =>
  usageOf([
    ...[
      account("north", 100, 86),
      account("south", 73, 64),
      account("harbour", 41, 57),
    ].slice(0, count - 1),
    account("pier-two-long", 8, 12, inUse(30)),
  ]);

/** `count` accounts with the longest figures, the first three of them active. */
export const fullAccounts = (count) =>
  usageOf(
    ["north", "pier-two", "harbour", "south", "lighthouse"]
      .slice(0, count)
      .map((label, index) =>
        account(label, 100, 100, index < 3 ? inUse(30) : {}),
      ),
  );

export const OLD_READING = usageOf([
  account("north", 62, 38, { status: "stale", ageSeconds: 3600 }),
  account("south", 41, 57, { status: "stale", ageSeconds: 3600 }),
]);

export const SIGN_IN_NEEDED = usageOf([
  ...TWO_ACTIVE.accounts.slice(0, 3),
  { label: "harbour", status: "sign_in_needed" },
]);

export const NO_READING = {
  enabled: true,
  state: "no_reading_yet",
  intervalMinutes: 5,
};

/* The five minutes of a graph. */
const HISTORY = Array.from({ length: 60 }, (_, index) => ({
  at: fromNow((index - 59) * SAMPLE_MS),
  percent: Math.round(38 + 22 * Math.sin(index / 6) + (index % 5) * 3),
}));

/** A machine's figures, `sessions` given as CPU percentage and GiB by session id. */
export function machineOf(sessions = {}) {
  return {
    cpu: { state: "ok", percent: HISTORY.at(-1).percent, history: HISTORY },
    memory: {
      state: "ok",
      usedBytes: 11 * GIB,
      totalBytes: 32 * GIB,
      history: HISTORY.map(({ at, percent }) => ({
        at,
        usedBytes: (8 + percent / 20) * GIB,
      })),
    },
    sessions: {
      state: "ok",
      list: Object.entries(sessions).map(([sessionId, [cpuPercent, gib]]) => ({
        sessionId,
        state: "ok",
        cpuPercent,
        memoryBytes: gib * GIB,
      })),
      other: { cpuPercent: 6, memoryBytes: 2 * GIB },
    },
  };
}

export const MEASURING_MACHINE = {
  cpu: { state: "measuring", history: [] },
  memory: { state: "measuring", totalBytes: 32 * GIB, history: [] },
  sessions: { state: "measuring", list: [] },
};
