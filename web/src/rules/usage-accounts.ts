/* What is shown of the usage of the subscriptions: the accounts in their order, their windows and
   their words. `now` is the device's time in milliseconds. */

import type {
  UsageAccount,
  UsageReply,
  UsageTold,
  UsageWindow,
} from "../payloads.ts";
import type { Answered } from "./answered.ts";
import { countedAt } from "./host-away.ts";
import {
  agoAfter,
  agoSpoken,
  instant,
  timeLeft,
  unbroken,
} from "./time-ago.ts";

export type UsagePart =
  | { kind: "nothing" }
  | { kind: "quiet"; words: string; reason: string | null }
  | {
      kind: "accounts";
      accounts: AccountView[];
      /** How many the server did not send. */
      leftOut: number;
      reason: string | null;
    };

export type AccountView = {
  label: string;
  /** The reading is not a current one. */
  isOld: boolean;
  fiveHour: WindowView | null;
  sevenDay: WindowView | null;
  /** Stands in place of the windows. */
  line: string | null;
  /** How old the reading is, where it is not current. */
  age: string | null;
  /** The age without its "read", for where only little room is. */
  ago: string | null;
  activity: Activity | null;
};

/* What is said below all of the usage. */
export type UsageFoot = {
  /** When the server read it. */
  read: string | null;
  /** What "active" means. */
  active: string | null;
};

export type WindowView =
  | { kind: "ended"; words: string }
  | {
      kind: "current";
      percent: string | null;
      /** Of a bar, from 0 to 1. */
      share: number | null;
      timeLeft: { short: string; long: string } | null;
    };

export type Activity = {
  state: "active" | "not_active" | "not_known";
  words: string;
  /** What a screen reader says of an account in use, null for any other. */
  spoken: string | null;
};

const UNAVAILABLE = "usage not available";
const NO_ACCOUNTS = "no accounts in cswap";
const QUIET: Record<string, string> = {
  no_reading_yet: "no usage reading yet",
  not_available: UNAVAILABLE,
  no_accounts: NO_ACCOUNTS,
};

const REASONS: Record<string, string> = {
  tool_not_found: "cswap was not found",
  run_not_started: "the reading could not be started",
  too_much_output: "cswap answered with too much",
  took_too_long: "cswap took too long",
  no_answer: "cswap gave no answer",
  unreadable_answer: "the answer of cswap could not be read",
  tool_error: "cswap reported an error",
  unsupported_version: "this version of cswap is not supported",
  run_under_way: "a reading is still under way",
  no_recent_run: "no reading ran lately",
};
const OTHER_REASON = "the reading did not succeed";

/* The statuses without limits to read; such accounts stand last. */
const WITHOUT_LIMITS: Record<string, string> = {
  sign_in_needed: "sign in again in cswap",
  no_credentials: "no credentials in cswap",
  api_key: "an API key has no limits",
};
const UNREADABLE = "could not be read";

const GROUPS = { current: 0, old: 1, unreadable: 2, withoutLimits: 3 };

export function isUsageReply(body: unknown): body is UsageReply {
  const sent = body as Partial<UsageTold> | null;
  if (typeof sent?.enabled !== "boolean") return false;
  if (!sent.enabled) return true;
  const { state, accounts = [] } = sent;
  return (
    typeof state === "string" &&
    Array.isArray(accounts) &&
    accounts.every(
      (account) =>
        typeof account?.label === "string" &&
        typeof account.status === "string",
    )
  );
}

/* The server is known to tell no usage: it cannot, or it is switched off there. */
export function isUsageMissing(held: Answered<UsageReply>): boolean {
  return (
    held.kind === "absent" || (held.kind === "answered" && !held.reply.enabled)
  );
}

/* While the host is away, `isAway`, what is counted on from the answer stands at it, and the current
   readings tell their age as old ones do. */
export function usagePart(
  held: Answered<UsageReply>,
  now: number,
  isAway = false,
): UsagePart {
  if (held.kind !== "answered" || !held.reply.enabled)
    return { kind: "nothing" };
  const { reply, at } = held;
  const { state, accounts = [] } = reply;
  const reason =
    state === "not_available" || state === "stale"
      ? (REASONS[reply.reason ?? ""] ?? OTHER_REASON)
      : null;
  const quiet = QUIET[state];
  if (quiet !== undefined || accounts.length === 0) {
    const words =
      quiet ??
      (state === "stale" || state === "ok" ? NO_ACCOUNTS : UNAVAILABLE);
    return { kind: "quiet", words, reason };
  }
  const counted = countedAt(now, isAway, at);
  const answer = {
    reply,
    now,
    isAway,
    counted,
    since: sinceAnswer(at, now),
    countedSince: sinceAnswer(at, counted),
  };
  return {
    kind: "accounts",
    accounts: inOrder(accounts, answer).map((account) =>
      accountView(account, answer),
    ),
    leftOut: reply.accountsLeftOut ?? 0,
    reason,
  };
}

/* The accounts that stand in a form with `places` places, and how many of those sent do not. */
export function shortForm(
  accounts: AccountView[],
  places: number,
): { shown: AccountView[]; more: number } {
  const shown = accounts.slice(0, places);
  return { shown, more: accounts.length - shown.length };
}

export function leftOutWords(leftOut: number): string | null {
  if (leftOut === 0) return null;
  return (
    leftOut + " more " + (leftOut === 1 ? "account" : "accounts") + " left out"
  );
}

export function usageFoot(
  held: Answered<UsageReply>,
  now: number,
): UsageFoot | null {
  if (held.kind !== "answered" || !held.reply.enabled) return null;
  const { readSecondsAgo, activeWithinMinutes: within } = held.reply;
  return {
    read:
      readSecondsAgo === undefined
        ? null
        : "Usage read " +
          agoAfter(readSecondsAgo * 1000 + sinceAnswer(held.at, now)),
    active:
      within === undefined
        ? null
        : `Active: use rose in a reading of the last ${within} min. It follows the readings, so it can lag.`,
  };
}

function sinceAnswer(at: number, now: number): number {
  return Math.max(0, now - at);
}

/* An answer and the times at which it is shown. */
type ShownAnswer = {
  reply: UsageTold;
  /** The real time, which says what has ended and how old a reading is. */
  now: number;
  isAway: boolean;
  /** The time to which what is counted on from the answer has come. */
  counted: number;
  /** Milliseconds from the answer to `now`, and to `counted`. */
  since: number;
  countedSince: number;
};

/* By group and, within the current readings, those that their use puts first and then by the higher
   share. Sorting is stable, so every tie stands as the server has it. */
function inOrder(
  accounts: UsageAccount[],
  { reply, countedSince, now }: ShownAnswer,
): UsageAccount[] {
  const ranked = accounts.map((account) => ({
    account,
    ...standing(account, reply.state === "stale", now),
  }));
  const first = putFirstByUse(
    ranked
      .filter(({ group }) => group === GROUPS.current)
      .map(({ account }) => account),
    reply.activeWithinMinutes,
    countedSince,
  );
  ranked.sort((one, other) => one.group - other.group || other.most - one.most);
  return [...new Set([...first, ...ranked.map(({ account }) => account)])];
}

/* The active accounts, the one whose use rose last before the others, or with none active the one
   whose rise was seen last. */
function putFirstByUse(
  current: UsageAccount[],
  withinMinutes: number | undefined,
  since: number,
): UsageAccount[] {
  if (withinMinutes === undefined) return [];
  /* One without a known time of its rise comes after those with one. */
  const roseAgo = ({ roseSecondsAgo }: UsageAccount) =>
    roseSecondsAgo ?? Number.MAX_VALUE;
  const lastRoseFirst = (one: UsageAccount, other: UsageAccount) =>
    roseAgo(one) - roseAgo(other);
  const active = current.filter((account) =>
    isActive(account, withinMinutes, since),
  );
  if (active.length > 0) return active.sort(lastRoseFirst);
  return current
    .filter(({ roseSecondsAgo }) => roseSecondsAgo !== undefined)
    .sort(lastRoseFirst)
    .slice(0, 1);
}

/* The group in which an account stands, and its higher share. */
function standing(
  account: UsageAccount,
  isStale: boolean,
  now: number,
): { group: number; most: number } {
  const { status, fiveHour, sevenDay } = account;
  const unranked = (group: number) => ({ group, most: 0 });
  if (Object.hasOwn(WITHOUT_LIMITS, status))
    return unranked(GROUPS.withoutLimits);
  if (status !== "ok" && status !== "stale") return unranked(GROUPS.unreadable);
  const windows = [fiveHour, sevenDay].filter((window) => window !== undefined);
  const running = windows.filter((window) => !hasEnded(window, now));
  const haveAllEnded = windows.length > 0 && running.length === 0;
  if (status === "stale" || isStale || haveAllEnded)
    return unranked(GROUPS.old);
  const percents = running.map((window) =>
    window.ended ? -1 : (window.percent ?? -1),
  );
  return { group: GROUPS.current, most: Math.max(-1, ...percents) };
}

function accountView(account: UsageAccount, answer: ShownAnswer): AccountView {
  const { label, status } = account;
  const { reply, now, isAway, counted, since, countedSince } = answer;
  const isOld = status !== "ok" || reply.state === "stale";
  if (status !== "ok" && status !== "stale")
    return {
      label,
      isOld,
      fiveHour: null,
      sevenDay: null,
      line: WITHOUT_LIMITS[status] ?? UNREADABLE,
      age: null,
      ago: null,
      activity: null,
    };
  const ageSeconds = account.ageSeconds ?? reply.readSecondsAgo;
  const ago =
    (isOld || isAway) && ageSeconds !== undefined
      ? agoAfter(ageSeconds * 1000 + since)
      : null;
  return {
    label,
    isOld,
    fiveHour: windowView(account.fiveHour, now, counted),
    sevenDay: windowView(account.sevenDay, now, counted),
    line: null,
    age: ago === null ? null : unbroken("read ") + ago,
    ago,
    activity: activity(account, reply.activeWithinMinutes, since, countedSince),
  };
}

function hasEnded(window: UsageWindow, now: number): boolean {
  if (window.ended) return true;
  const resets = instant(window.resetsAt);
  return resets !== null && resets <= now;
}

function windowView(
  window: UsageWindow | undefined,
  now: number,
  counted: number,
): WindowView | null {
  if (!window) return null;
  if (window.ended || hasEnded(window, now))
    return { kind: "ended", words: "window ended" };
  const { percent } = window;
  const resets = instant(window.resetsAt);
  const left = resets === null ? null : timeLeft(resets - counted);
  return {
    kind: "current",
    percent: percent === undefined ? null : percentText(percent),
    share:
      percent === undefined ? null : Math.min(1, Math.max(0, percent / 100)),
    timeLeft:
      left === null
        ? null
        : { short: left, long: unbroken("resets in ") + left },
  };
}

/* 100 is only said of a limit that is reached. */
function percentText(percent: number): string {
  const whole = Math.round(percent);
  return (percent < 100 ? Math.min(whole, 99) : whole) + "%";
}

/* How long ago the use rose, `since` milliseconds after the answer. */
function risen({ roseSecondsAgo }: UsageAccount, since: number): number | null {
  return roseSecondsAgo === undefined ? null : roseSecondsAgo * 1000 + since;
}

/* Whether the account is in use `since` milliseconds after the answer: a rise that is by then older
   than the window has lapsed. */
function isActive(
  account: UsageAccount,
  withinMinutes: number,
  since: number,
): boolean {
  const rose = risen(account, since);
  return (
    account.active === true && (rose === null || rose <= withinMinutes * 60000)
  );
}

/* What can be said of the account being in use, `since` milliseconds after the answer. A use that
   has lapsed by `countedSince` is not known rather than over: a later reading may show another. */
function activity(
  account: UsageAccount,
  withinMinutes: number | undefined,
  since: number,
  countedSince: number,
): Activity | null {
  if (withinMinutes === undefined) return null;
  const rose = risen(account, since);
  const lastRose = rose === null ? null : "last rose " + agoAfter(rose);
  if (account.active === false) {
    const none = "no rise in the last " + withinMinutes + " min";
    return {
      state: "not_active",
      words: lastRose ? none + " · " + lastRose : none,
      spoken: null,
    };
  }
  if (isActive(account, withinMinutes, countedSince))
    return {
      state: "active",
      words: lastRose ? "active · use " + lastRose : "active",
      spoken: rose === null ? "active" : "active, use rose " + agoSpoken(rose),
    };
  return { state: "not_known", words: "not known yet", spoken: null };
}
