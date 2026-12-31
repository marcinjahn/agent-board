/* What the short forms of the usage and the machine show: which of their parts stand, how much they
   have room for, and what a screen reader says of them. */

import type { MachineReply, UsageReply } from "../payloads.ts";
import type { Answered } from "./answered.ts";
import { isMachineMissing } from "./machine-meters.ts";
import type { Meter } from "./machine-meters.ts";
import { isUsageMissing, LEVEL_WORDS } from "./usage-accounts.ts";
import type { AccountView, UseLevel, WindowView } from "./usage-accounts.ts";

/* Widths of the page from which the strip shows more. */
export const THREE_ACCOUNTS = "(min-width: 1300px)";
export const MOST_CPU = "(min-width: 1400px)";

/* Both stand until the server is known to tell nothing of them, so that a first answer moves
   nothing. */
export function standingParts(
  usage: Answered<UsageReply>,
  machine: Answered<MachineReply>,
): { usage: boolean; machine: boolean } {
  return { usage: !isUsageMissing(usage), machine: !isMachineMissing(machine) };
}

/* Whether the short forms say that the host is not reached: only where neither part has anything else
   to show. */
export function saysNotReached(
  usage: Answered<UsageReply>,
  machine: Answered<MachineReply>,
  isOffline: boolean,
): boolean {
  const isUsageEmpty = usage.kind === "awaited" || isUsageMissing(usage);
  const isMachineEmpty =
    machine.kind === "awaited" || isMachineMissing(machine);
  return isOffline && isUsageEmpty && isMachineEmpty;
}

export function accountSpoken(account: AccountView): string {
  const { label, activity, line, age, fiveHour, sevenDay } = account;
  const isCurrent = age === null;
  const said = [
    activity?.spoken,
    line,
    windowSpoken("5 hours", fiveHour, isCurrent),
    windowSpoken("week", sevenDay, isCurrent),
    age,
  ].filter((words) => !!words);
  return said.length > 0 ? label + ": " + said.join(", ") : label;
}

export function meterSpoken(name: string, meter: Meter): string {
  return name + " " + (meter.figure ?? meter.words ?? "");
}

/* `level` is the worst among those accounts, where the count is marked with it. */
export function moreAccountsSpoken(
  more: number,
  level: UseLevel | null = null,
): string {
  const counted = more + (more === 1 ? " more account" : " more accounts");
  if (level === null) return counted;
  const which = more === 1 ? "" : "at least one ";
  return `${counted}, ${which}${LEVEL_WORDS[level]}`;
}

function windowSpoken(
  name: string,
  window: WindowView | null,
  isCurrent: boolean,
): string | null {
  if (!window) return null;
  if (window.kind === "ended") return name + " " + window.words;
  const { percent, timeLeft, level } = window;
  const said = [
    percent,
    level && LEVEL_WORDS[level],
    isCurrent ? timeLeft?.long : null,
  ].filter((words) => !!words);
  return said.length > 0 ? name + " " + said.join(", ") : null;
}
