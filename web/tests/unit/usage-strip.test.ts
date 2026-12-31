import assert from "node:assert";
import { test } from "vitest";

import type { MachineReply, UsageReply } from "../../src/payloads.ts";
import type { Answered } from "../../src/rules/answered.ts";
import type { Meter } from "../../src/rules/machine-meters.ts";
import type {
  AccountView,
  WindowView,
} from "../../src/rules/usage-accounts.ts";
import {
  accountSpoken,
  meterSpoken,
  moreAccountsSpoken,
  saysNotReached,
  standingParts,
} from "../../src/rules/usage-strip.ts";
import measuring from "../fixtures/payloads/machine-measuring.ts";

const answered = <Reply>(reply: Reply): Answered<Reply> => ({
  kind: "answered",
  at: 0,
  reply,
});

const AWAITED = { kind: "awaited" } as const;
const ABSENT = { kind: "absent" } as const;
const USAGE_OFF = answered<UsageReply>({ enabled: false });
const UNMETERED = answered<MachineReply>({
  ...measuring,
  cpu: { state: "not_available", history: [] },
  memory: { state: "not_available", history: [] },
});

const current = (percent: string | null, left: string | null): WindowView => ({
  kind: "current",
  percent,
  share: null,
  timeLeft: left === null ? null : { short: left, long: "resets in " + left },
  level: null,
});

const account = (fields: Partial<AccountView>): AccountView => ({
  label: "north",
  isOld: false,
  fiveHour: null,
  sevenDay: null,
  line: null,
  age: null,
  ago: null,
  activity: null,
  level: null,
  ...fields,
});

const meter = (fields: Partial<Meter>): Meter => ({
  state: "ok",
  words: null,
  figure: null,
  percent: null,
  share: null,
  ...fields,
});

test("a part stands until the server is known to tell nothing of it", () => {
  const both = { usage: true, machine: true };
  assert.deepStrictEqual(standingParts(AWAITED, AWAITED), both);
  assert.deepStrictEqual(standingParts(AWAITED, answered(measuring)), both);
  assert.deepStrictEqual(standingParts(USAGE_OFF, AWAITED), {
    usage: false,
    machine: true,
  });
  assert.deepStrictEqual(standingParts(AWAITED, UNMETERED), {
    usage: true,
    machine: false,
  });
  assert.deepStrictEqual(standingParts(ABSENT, ABSENT), {
    usage: false,
    machine: false,
  });
});

test("the host is said to be not reached only where neither part has anything to show", () => {
  const NO_READING = answered<UsageReply>({
    enabled: true,
    state: "no_reading_yet",
    intervalMinutes: 5,
    activeWithinMinutes: 20,
  });
  for (const usage of [AWAITED, USAGE_OFF, ABSENT])
    for (const machine of [AWAITED, UNMETERED, ABSENT]) {
      assert.strictEqual(saysNotReached(usage, machine, true), true);
      assert.strictEqual(saysNotReached(usage, machine, false), false);
    }
  assert.strictEqual(saysNotReached(NO_READING, AWAITED, true), false);
  assert.strictEqual(saysNotReached(AWAITED, answered(measuring), true), false);
});

test("an account is said with its use, its windows and their times left", () => {
  assert.strictEqual(
    accountSpoken(
      account({
        activity: {
          state: "active",
          words: "",
          spoken: "active, use rose 4 minutes ago",
        },
        fiveHour: current("42%", "2 h"),
        sevenDay: current("71%", null),
      }),
    ),
    "north: active, use rose 4 minutes ago, 5 hours 42%, resets in 2 h, week 71%",
  );
});

test("an account whose use is not known to rise is said without it", () => {
  assert.strictEqual(
    accountSpoken(
      account({
        activity: { state: "not_known", words: "not known yet", spoken: null },
        fiveHour: { kind: "ended", words: "window ended" },
        sevenDay: current(null, null),
      }),
    ),
    "north: 5 hours window ended",
  );
});

test("an old reading is said with its age in place of the times left", () => {
  assert.strictEqual(
    accountSpoken(
      account({
        isOld: true,
        fiveHour: current("42%", "2 h"),
        age: "read 26 min ago",
      }),
    ),
    "north: 5 hours 42%, read 26 min ago",
  );
});

test("an account is said with which window is running out", () => {
  const nearly = { ...current("85%", "2 h"), level: "nearly_used_up" as const };
  const used = { ...current("100%", "3 d"), level: "used_up" as const };
  assert.strictEqual(
    accountSpoken(account({ fiveHour: nearly, sevenDay: used })),
    "north: 5 hours 85%, nearly used up, resets in 2 h, week 100%, used up, resets in 3 d",
  );
  assert.strictEqual(
    accountSpoken(
      account({ isOld: true, sevenDay: nearly, age: "read 26 min ago" }),
    ),
    "north: week 85%, nearly used up, read 26 min ago",
  );
});

test("an account without windows is said with its line", () => {
  assert.strictEqual(
    accountSpoken(account({ line: "could not be read" })),
    "north: could not be read",
  );
  assert.strictEqual(accountSpoken(account({})), "north");
});

test("a meter is said with its figure, or what stands in its place", () => {
  assert.strictEqual(meterSpoken("CPU", meter({ figure: "23%" })), "CPU 23%");
  assert.strictEqual(
    meterSpoken("Memory", meter({ state: "measuring", words: "measuring" })),
    "Memory measuring",
  );
});

test("the accounts that do not stand are counted", () => {
  assert.strictEqual(moreAccountsSpoken(1), "1 more account");
  assert.strictEqual(moreAccountsSpoken(3), "3 more accounts");
  assert.strictEqual(
    moreAccountsSpoken(1, "nearly_used_up"),
    "1 more account, nearly used up",
  );
  assert.strictEqual(
    moreAccountsSpoken(3, "used_up"),
    "3 more accounts, at least one used up",
  );
});
