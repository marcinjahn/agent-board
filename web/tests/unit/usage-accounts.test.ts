import assert from "node:assert";
import { test } from "vitest";

import type {
  UsageAccount,
  UsageReply,
  UsageTold,
} from "../../src/payloads.ts";
import type { Answered } from "../../src/rules/answered.ts";
import {
  isUsageMissing,
  isUsageReply,
  leftOutWords,
  shortForm,
  usageFoot,
  usagePart,
} from "../../src/rules/usage-accounts.ts";
import off from "../fixtures/payloads/usage-off.ts";
import told from "../fixtures/payloads/usage.ts";

const NOW = Date.parse("2030-01-01T04:00:00Z");
const MINUTE = 60_000;

/* The words as they read, with every space a plain one. */
const plain = (value: unknown): unknown =>
  JSON.parse(JSON.stringify(value).replaceAll("\u00a0", " "));

const inMinutes = (minutes: number) =>
  new Date(NOW + minutes * MINUTE).toISOString();

const row = (
  label: string,
  more: Partial<UsageAccount> = {},
): UsageAccount => ({ label, status: "ok", ...more });

const used = (
  label: string,
  percent: number,
  more: Partial<UsageAccount> = {},
) =>
  row(label, {
    fiveHour: { percent, resetsAt: inMinutes(134) },
    ...more,
  });

const answered = (reply: Partial<UsageTold>): Answered<UsageReply> => ({
  kind: "answered",
  at: NOW,
  reply: {
    enabled: true,
    state: "ok",
    intervalMinutes: 5,
    activeWithinMinutes: 20,
    ...reply,
  },
});

function partOf(reply: Partial<UsageTold>, now = NOW) {
  return usagePart(answered(reply), now);
}

function accountsOf(reply: Partial<UsageTold>, now = NOW) {
  const part = partOf(reply, now);
  assert.ok(part.kind === "accounts", part.kind);
  return part.accounts;
}

const only = (account: UsageAccount, now = NOW) =>
  accountsOf({ accounts: [account] }, now)[0]!;

const labels = (reply: Partial<UsageTold>, now = NOW) =>
  accountsOf(reply, now).map(({ label }) => label);

test("the server's answers are told apart from anything else", () => {
  for (const reply of [told, off]) assert.ok(isUsageReply(reply));
  for (const other of [null, "no", {}, { enabled: true }])
    assert.ok(!isUsageReply(other));
  assert.ok(!isUsageReply({ enabled: true, state: "ok", accounts: [{}] }));
});

test("nothing is shown before an answer, without the route or with usage off", () => {
  const none: Answered<UsageReply>[] = [
    { kind: "awaited" },
    { kind: "absent" },
    { kind: "answered", reply: off, at: NOW },
  ];
  for (const held of none)
    assert.deepStrictEqual(usagePart(held, NOW), { kind: "nothing" });
});

test("usage is missing without the route or switched off, but not before an answer", () => {
  assert.ok(isUsageMissing({ kind: "absent" }));
  assert.ok(isUsageMissing({ kind: "answered", reply: off, at: NOW }));
  assert.ok(!isUsageMissing({ kind: "awaited" }));
  assert.ok(!isUsageMissing(answered({ state: "not_available" })));
});

test("a part without accounts is one quiet line, with its reason where there is one", () => {
  const expected: [Partial<UsageTold>, string, string | null][] = [
    [{ state: "no_reading_yet" }, "no usage reading yet", null],
    [{ state: "no_accounts", accounts: [] }, "no accounts in cswap", null],
    [{ state: "ok", accounts: [] }, "no accounts in cswap", null],
    [
      { state: "not_available", reason: "tool_not_found" },
      "usage not available",
      "cswap was not found",
    ],
    [
      { state: "not_available", reason: "something_newer" },
      "usage not available",
      "the reading did not succeed",
    ],
    [
      { state: "stale", reason: "no_recent_run" },
      "no accounts in cswap",
      "no reading ran lately",
    ],
    [{ state: "something_newer" }, "usage not available", null],
  ];
  for (const [reply, words, reason] of expected)
    assert.deepStrictEqual(partOf(reply), { kind: "quiet", words, reason });
});

test("each reason of the server has its own words", () => {
  const reasons = [
    "tool_not_found",
    "run_not_started",
    "too_much_output",
    "took_too_long",
    "no_answer",
    "unreadable_answer",
    "tool_error",
    "unsupported_version",
    "run_under_way",
    "no_recent_run",
    "unknown",
  ];
  const said = reasons.map((reason) => {
    const part = partOf({ state: "not_available", reason });
    assert.ok(part.kind === "quiet");
    return part.reason;
  });
  assert.strictEqual(new Set(said).size, reasons.length);
});

test("current readings stand first, by the higher of their windows, ties as the server has them", () => {
  const accounts = [
    used("north", 20),
    used("south", 10, {
      sevenDay: { percent: 90, resetsAt: inMinutes(3000) },
    }),
    used("harbour", 20),
    row("pier-two"),
  ];
  assert.deepStrictEqual(labels({ accounts }), [
    "south",
    "north",
    "harbour",
    "pier-two",
  ]);
});

test("then old and ended readings, then unreadable ones, and last those without limits", () => {
  const accounts = [
    row("key", { status: "api_key" }),
    row("broken", { status: "error" }),
    row("ended", { fiveHour: { ended: true } }),
    used("signed-out", 99, { status: "sign_in_needed", active: true }),
    used("old", 95, { status: "stale" }),
    row("new", { status: "something_newer" }),
    row("bare", { status: "no_credentials" }),
    used("busy", 1),
  ];
  assert.deepStrictEqual(labels({ accounts }), [
    "busy",
    "ended",
    "old",
    "broken",
    "new",
    "key",
    "signed-out",
    "bare",
  ]);
});

test("in a stale answer no reading is current, and being active moves nobody", () => {
  const accounts = [
    used("north", 10),
    used("south", 80, { active: true }),
    row("key", { status: "api_key" }),
  ];
  assert.deepStrictEqual(labels({ state: "stale", accounts }), [
    "north",
    "south",
    "key",
  ]);
  const stale = accountsOf({ state: "stale", accounts });
  assert.ok(stale.every(({ isOld }) => isOld));
  assert.deepStrictEqual(labels({ accounts }), ["south", "north", "key"]);
});

test("a window that passes while the page is open ends, also for the order", () => {
  const accounts = [
    used("north", 90, {
      fiveHour: { percent: 90, resetsAt: inMinutes(10) },
    }),
    used("south", 40),
  ];
  const later = NOW + 10 * MINUTE;
  assert.deepStrictEqual(labels({ accounts }), ["north", "south"]);
  assert.deepStrictEqual(labels({ accounts }, later), ["south", "north"]);
  assert.deepStrictEqual(accountsOf({ accounts }, later)[1]!.fiveHour, {
    kind: "ended",
    words: "window ended",
  });
});

const inUse = (roseSecondsAgo?: number): Partial<UsageAccount> => ({
  active: true,
  roseSecondsAgo,
});

test("an active account stands before a fuller one that is not active", () => {
  const accounts = [used("north", 90), used("south", 10, inUse(30))];
  assert.deepStrictEqual(labels({ accounts }), ["south", "north"]);
});

test("of active accounts the one whose use rose last is first, one without a known rise last", () => {
  const accounts = [
    used("north", 40, inUse()),
    used("south", 90, inUse(200)),
    used("harbour", 10, inUse(30)),
    used("pier-two", 99),
  ];
  assert.deepStrictEqual(labels({ accounts }), [
    "harbour",
    "south",
    "north",
    "pier-two",
  ]);
});

test("active accounts that the rise does not tell apart stand as the server has them", () => {
  for (const rose of [30, undefined]) {
    const accounts = [
      used("north", 10, inUse(rose)),
      used("south", 90, inUse(rose)),
    ];
    assert.deepStrictEqual(labels({ accounts }), ["north", "south"], `${rose}`);
  }
});

test("with no account active the one whose rise was seen last is first and unmarked", () => {
  const accounts = [
    used("north", 90),
    used("harbour", 20, { roseSecondsAgo: 7200 }),
    used("south", 10, { active: false, roseSecondsAgo: 3600 }),
    used("pier-two", 50),
  ];
  assert.deepStrictEqual(labels({ accounts }), [
    "south",
    "north",
    "pier-two",
    "harbour",
  ]);
  assert.strictEqual(
    accountsOf({ accounts })[0]!.activity?.state,
    "not_active",
  );
});

test("of equal last rises only the first in the server's order goes before the fuller ones", () => {
  const accounts = [
    used("north", 90),
    used("south", 10, { roseSecondsAgo: 3600 }),
    used("harbour", 20, { roseSecondsAgo: 3600 }),
  ];
  assert.deepStrictEqual(labels({ accounts }), ["south", "north", "harbour"]);
});

test("with no rise known the accounts stand by their shares", () => {
  const accounts = [used("north", 10, { active: false }), used("south", 90)];
  assert.deepStrictEqual(labels({ accounts }), ["south", "north"]);
});

test("a mark that lapses with the page's clock leaves the account in its place", () => {
  const accounts = [used("north", 90), used("south", 10, inUse(4 * 60))];
  const later = NOW + 17 * MINUTE;
  for (const now of [NOW, later])
    assert.deepStrictEqual(labels({ accounts }, now), ["south", "north"]);
  assert.strictEqual(
    accountsOf({ accounts }, later)[0]!.activity?.state,
    "not_known",
  );
});

test("an account whose mark has lapsed stands by its share while another is active", () => {
  const accounts = [
    used("north", 90),
    used("south", 10, inUse(4 * 60)),
    used("harbour", 5, inUse()),
  ];
  assert.deepStrictEqual(labels({ accounts }), ["south", "harbour", "north"]);
  assert.deepStrictEqual(labels({ accounts }, NOW + 17 * MINUTE), [
    "harbour",
    "north",
    "south",
  ]);
});

test("an account without a current reading is not moved by its use", () => {
  const accounts = [
    used("signed-out", 99, { status: "sign_in_needed", ...inUse(1) }),
    used("old", 95, { status: "stale", ...inUse(1) }),
    row("ended", { fiveHour: { ended: true }, ...inUse(1) }),
    used("north", 90),
    used("south", 10, { roseSecondsAgo: 3600 }),
  ];
  assert.deepStrictEqual(labels({ accounts }), [
    "south",
    "north",
    "old",
    "ended",
    "signed-out",
  ]);
});

test("where the answer does not say how active is measured, the use moves nobody", () => {
  const accounts = [used("north", 90), used("south", 10, inUse(30))];
  assert.deepStrictEqual(labels({ activeWithinMinutes: undefined, accounts }), [
    "north",
    "south",
  ]);
});

test("a short form of one place shows the account in use and counts the others", () => {
  const accounts = accountsOf({
    accounts: [
      used("north", 100),
      used("harbour", 50),
      used("south", 10, inUse(30)),
    ],
  });
  const { shown, more } = shortForm(accounts, 1);
  assert.deepStrictEqual(
    [shown.map(({ label }) => label), more],
    [["south"], 2],
  );
});

test("a short form tells the worst level among the accounts it leaves out", () => {
  const worstLeftOut = (...others: number[]) =>
    shortForm(
      accountsOf({
        warnAtPercent: 80,
        accounts: [
          used("north", 100, inUse(30)),
          ...others.map((percent, index) => used("other-" + index, percent)),
        ],
      }),
      1,
    ).moreLevel;
  assert.strictEqual(worstLeftOut(), null);
  assert.strictEqual(worstLeftOut(79, 10), null);
  assert.strictEqual(worstLeftOut(10, 82), "nearly_used_up");
  assert.strictEqual(worstLeftOut(82, 100, 10), "used_up");
});

test("a short form shows its places and counts the other accounts the server sent", () => {
  const form = (count: number, places: number) => {
    const accounts = Array.from({ length: count }, (_, index) =>
      used("account-" + index, index),
    );
    const part = partOf({ accounts, accountsLeftOut: 3 });
    if (part.kind !== "accounts") return null;
    assert.strictEqual(part.leftOut, 3);
    const { shown, more } = shortForm(part.accounts, places);
    return [shown.length, more];
  };
  assert.strictEqual(form(0, 2), null);
  assert.deepStrictEqual(form(1, 2), [1, 0]);
  assert.deepStrictEqual(form(2, 1), [1, 1]);
  assert.deepStrictEqual(form(8, 3), [3, 5]);
});

test("an account without limits is not the only one shown while another exists", () => {
  const accounts = accountsOf({
    accounts: [
      row("key", { status: "api_key" }),
      row("broken", { status: "unknown" }),
    ],
  });
  assert.strictEqual(shortForm(accounts, 1).shown[0]!.label, "broken");
});

test("a window says its percentage, but 100 only when it is reached", () => {
  const expected: [percent: number, text: string, share: number][] = [
    [0, "0%", 0],
    [12.5, "13%", 0.125],
    [99.4, "99%", 0.994],
    [99.9, "99%", 0.999],
    [100, "100%", 1],
    [130.6, "131%", 1],
  ];
  for (const [percent, text, share] of expected) {
    const { fiveHour } = only(used("north", percent));
    assert.ok(fiveHour?.kind === "current");
    assert.strictEqual(fiveHour.percent, text);
    assert.ok(Math.abs(fiveHour.share! - share) < 1e-9, `${percent}`);
  }
});

/* The levels of an account and of each of its windows, from a share of 80 unless another is told. */
function levelsOf(
  more: Partial<UsageAccount>,
  reply: Partial<UsageTold> = { warnAtPercent: 80 },
) {
  const account = accountsOf({ ...reply, accounts: [row("north", more)] })[0]!;
  const ofWindow = (window: typeof account.fiveHour) =>
    window?.kind === "current" ? window.level : null;
  return [
    account.level,
    ofWindow(account.fiveHour),
    ofWindow(account.sevenDay),
  ];
}

test("each window is judged by the number it shows, against the share that is told", () => {
  const nearly = "nearly_used_up";
  const expected: [percent: number, warnAt: number, level: string | null][] = [
    [79, 80, null],
    [79.4, 80, null],
    [79.5, 80, nearly],
    [80, 80, nearly],
    [81, 80, nearly],
    [99.9, 80, nearly],
    [100, 80, "used_up"],
    [130, 80, "used_up"],
    [49, 50, null],
    [50, 50, nearly],
    [1, 1, nearly],
    [99.9, 100, null],
    [100, 100, "used_up"],
  ];
  for (const [percent, warnAtPercent, level] of expected)
    for (const [window, levels] of [
      ["fiveHour", [level, level, null]],
      ["sevenDay", [level, null, level]],
    ] as const)
      assert.deepStrictEqual(
        levelsOf({ [window]: { percent } }, { warnAtPercent }),
        levels,
        `${window} at ${percent}, told ${warnAtPercent}`,
      );
});

test("a subscription is at the worse of its two windows", () => {
  const both = (five: number, week: number) =>
    levelsOf({ fiveHour: { percent: five }, sevenDay: { percent: week } });
  const nearly = "nearly_used_up";
  assert.deepStrictEqual(both(10, 20), [null, null, null]);
  assert.deepStrictEqual(both(90, 85), [nearly, nearly, nearly]);
  assert.deepStrictEqual(both(100, 85), ["used_up", "used_up", nearly]);
  assert.deepStrictEqual(both(85, 100), ["used_up", nearly, "used_up"]);
});

test("a window without a number is judged nothing, and so is an account without limits", () => {
  const none = [null, null, null];
  assert.deepStrictEqual(levelsOf({ fiveHour: {}, sevenDay: {} }), none);
  const ended = { percent: 100, resetsAt: inMinutes(0) };
  assert.deepStrictEqual(
    levelsOf({ fiveHour: ended, sevenDay: { ended: true } }),
    none,
  );
  for (const status of ["api_key", "sign_in_needed", "error"])
    assert.deepStrictEqual(
      levelsOf({ status, fiveHour: { percent: 100 } }),
      none,
      status,
    );
});

test("an old reading is judged like a current one", () => {
  const fiveHour = { percent: 90 };
  const nearly = ["nearly_used_up", "nearly_used_up", null];
  assert.deepStrictEqual(levelsOf({ status: "stale", fiveHour }), nearly);
  assert.deepStrictEqual(
    levelsOf({ fiveHour }, { state: "stale", warnAtPercent: 80 }),
    nearly,
  );
});

test("where the answer tells no share to warn from, only a limit that is reached is said", () => {
  assert.deepStrictEqual(levelsOf({ fiveHour: { percent: 99 } }, {}), [
    null,
    null,
    null,
  ]);
  assert.deepStrictEqual(levelsOf({ fiveHour: { percent: 100 } }, {}), [
    "used_up",
    "used_up",
    null,
  ]);
});

test("a window without a percentage or a reset has no figure, bar or time", () => {
  const { fiveHour, sevenDay } = only(row("north", { fiveHour: {} }));
  assert.deepStrictEqual(fiveHour, {
    kind: "current",
    percent: null,
    share: null,
    timeLeft: null,
    level: null,
  });
  assert.strictEqual(sevenDay, null);
});

test("the time until a reset is rounded down, in a short and a long form", () => {
  const expected: [minutes: number, short: string][] = [
    [0.5, "under 1 min"],
    [14.9, "14 min"],
    [120, "2 h"],
    [134, "2 h 14 min"],
    [24 * 60 - 1, "23 h 59 min"],
    [3 * 24 * 60 + 5 * 60 + 59, "3 d 5 h"],
  ];
  for (const [minutes, short] of expected) {
    const window = { percent: 1, resetsAt: inMinutes(minutes) };
    const { fiveHour } = only(row("north", { fiveHour: window }));
    assert.ok(fiveHour?.kind === "current");
    assert.deepStrictEqual(plain(fiveHour.timeLeft), {
      short,
      long: "resets in " + short,
    });
    assert.doesNotMatch(fiveHour.timeLeft!.long, / /);
  }
  const passed = { percent: 1, resetsAt: inMinutes(0) };
  assert.strictEqual(
    only(row("north", { fiveHour: passed })).fiveHour?.kind,
    "ended",
  );
});

test("an account whose limits cannot be shown has one line and nothing of an old reading", () => {
  const expected: [status: string, line: string][] = [
    ["sign_in_needed", "sign in again in cswap"],
    ["no_credentials", "no credentials in cswap"],
    ["api_key", "an API key has no limits"],
    ["error", "could not be read"],
    ["unknown", "could not be read"],
  ];
  for (const [status, line] of expected) {
    const account = used("north", 50, { status, ageSeconds: 900 });
    assert.deepStrictEqual(only(account), {
      label: "north",
      isOld: true,
      fiveHour: null,
      sevenDay: null,
      line,
      age: null,
      ago: null,
      activity: null,
      level: null,
    });
  }
});

test("a reading that is not current says its age, which grows with the page's clock", () => {
  const old = used("north", 5, { status: "stale", ageSeconds: 26 * 60 });
  assert.strictEqual(plain(only(old).age), "read 26 min ago");
  assert.strictEqual(plain(only(old, NOW + 5 * MINUTE).age), "read 31 min ago");
  assert.strictEqual(only(used("north", 5, { ageSeconds: 40 })).age, null);
  assert.strictEqual(plain(only(old).ago), "26 min ago");
  assert.strictEqual(only(used("north", 5, { ageSeconds: 40 })).ago, null);
});

test("the accounts that the server left out are counted in words", () => {
  assert.strictEqual(leftOutWords(0), null);
  assert.strictEqual(leftOutWords(1), "1 more account left out");
  assert.strictEqual(leftOutWords(3), "3 more accounts left out");
});

test("the foot says when usage was read and what active means", () => {
  const held = answered({ readSecondsAgo: 2 * 60 });
  assert.deepStrictEqual(plain(usageFoot(held, NOW + MINUTE)), {
    read: "Usage read 3 min ago",
    active:
      "Active: use rose in a reading of the last 20 min. It follows the readings, so it can lag.",
  });
  const bare = answered({ activeWithinMinutes: undefined });
  assert.deepStrictEqual(usageFoot(bare, NOW), { read: null, active: null });
  assert.strictEqual(usageFoot({ kind: "awaited" }, NOW), null);
  assert.strictEqual(
    usageFoot({ kind: "answered", reply: off, at: 0 }, 0),
    null,
  );
});

const activityOf = (more: Partial<UsageAccount>, now = NOW) =>
  plain(only(row("north", more), now).activity);

test("an account is active until its last rise is too long ago, and then not known", () => {
  const rose = { active: true, roseSecondsAgo: 4 * 60 };
  const active = {
    state: "active",
    words: "active · use last rose 4 min ago",
    spoken: "active, use rose 4 minutes ago",
  };
  assert.deepStrictEqual(activityOf(rose), active);
  assert.deepStrictEqual(activityOf({ active: true }), {
    state: "active",
    words: "active",
    spoken: "active",
  });
  assert.strictEqual(
    only(row("north", rose), NOW + 16 * MINUTE).activity?.state,
    "active",
  );
  assert.deepStrictEqual(activityOf(rose, NOW + 16 * MINUTE + 1000), {
    state: "not_known",
    words: "not known yet",
    spoken: null,
  });
});

test("an account that is not active says since when, and one not known says so", () => {
  assert.deepStrictEqual(activityOf({ active: false }), {
    state: "not_active",
    words: "no rise in the last 20 min",
    spoken: null,
  });
  assert.deepStrictEqual(
    activityOf({ active: false, roseSecondsAgo: 2 * 3600 }),
    {
      state: "not_active",
      words: "no rise in the last 20 min · last rose 2 h ago",
      spoken: null,
    },
  );
  assert.deepStrictEqual(activityOf({}), {
    state: "not_known",
    words: "not known yet",
    spoken: null,
  });
});

test("a server that does not say how active is measured gets no words about it", () => {
  const [account] = accountsOf({
    activeWithinMinutes: undefined,
    accounts: [row("north", { active: true, roseSecondsAgo: 1 })],
  });
  assert.strictEqual(account!.activity, null);
});

function accountsAfter(
  reply: Partial<UsageTold>,
  minutes: number,
  isFromBeforeAbsence: boolean,
) {
  const now = NOW + minutes * MINUTE;
  const part = usagePart(answered(reply), now, isFromBeforeAbsence);
  assert.ok(part.kind === "accounts");
  return part.accounts;
}

test("a current reading from before an absence of the host tells its age, which grows", () => {
  const reply = {
    readSecondsAgo: 40,
    accounts: [used("north", 5), used("south", 50)],
  };
  const ages = (minutes: number, isFromBeforeAbsence: boolean) =>
    plain(
      accountsAfter(reply, minutes, isFromBeforeAbsence).map(({ age }) => age),
    );
  assert.deepStrictEqual(ages(30, false), [null, null]);
  assert.deepStrictEqual(ages(0, true), ["read just now", "read just now"]);
  assert.deepStrictEqual(ages(30, true), [
    "read 30 min ago",
    "read 30 min ago",
  ]);
});

test("an absence of the host changes nothing of a current account but its age", () => {
  const reply = {
    readSecondsAgo: 40,
    accounts: [
      used("north", 5, { active: true, roseSecondsAgo: 4 * 60 }),
      used("south", 50),
    ],
  };
  const rest = (minutes: number, isFromBeforeAbsence: boolean) =>
    accountsAfter(reply, minutes, isFromBeforeAbsence).map((account) => ({
      ...account,
      age: null,
      ago: null,
    }));
  for (const minutes of [0, 30, 135])
    assert.deepStrictEqual(rest(minutes, true), rest(minutes, false));
});

test("old, unreadable and unlimited accounts are as they were after an absence", () => {
  const reply = {
    readSecondsAgo: 40,
    accounts: [
      used("old", 95, { status: "stale", ageSeconds: 600 }),
      row("broken", { status: "error" }),
      row("key", { status: "api_key" }),
    ],
  };
  assert.deepStrictEqual(
    accountsAfter(reply, 30, true),
    accountsAfter(reply, 30, false),
  );
});

test("the server's own sample is drawn in the order of its readings", () => {
  const part = usagePart({ kind: "answered", reply: told, at: NOW }, NOW);
  assert.ok(part.kind === "accounts");
  assert.deepStrictEqual(
    part.accounts.map(({ label }) => label),
    [
      "north",
      "south",
      "pier-two",
      "harbour",
      "boathouse",
      "lighthouse",
      "breakwater",
      "slipway",
    ],
  );
  assert.strictEqual(part.leftOut, 2);
});
