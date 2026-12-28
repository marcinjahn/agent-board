/* The notification switches and the subscription to push notifications. */

import { signal } from "@preact/signals";

import type { PushReply } from "../payloads.ts";
import type { Notice } from "../rules/notification-rules.ts";
import * as PushRules from "../rules/push-rules.ts";
import type { FailedPress, Switches } from "../rules/push-rules.ts";
import * as Remembered from "./remembered.ts";

/* Where the browser keeps each switch, by its name in the rules. */
export const SWITCH_KEYS: Record<keyof Switches, string> = {
  needsYou: Remembered.NOTIFY_PREF_KEY,
  turnEnded: Remembered.TURN_NOTIFY_PREF_KEY,
  reports: Remembered.REPORT_NOTIFY_PREF_KEY,
};

/* What each switch is while nothing is stored for it. */
const DEFAULTS: Switches = { needsYou: false, turnEnded: false, reports: true };

/* `unavailable` says why notifications cannot be used, or is "". `on` is which switches are on. */
export type SwitchFacts = { unavailable: string; on: Switches };

/* What readSwitchFacts() found last, null before the first time. */
export const switchFacts = signal<SwitchFacts | null>(null);

/* The switch whose tap is being carried out and what it was tapped to, null while none is. */
export const pendingSwitch = signal<{
  name: keyof Switches;
  on: boolean;
} | null>(null);

/* The last good answer of GET api/push. */
export const pushHost = signal<PushReply | null>(null);

/* What began a subscribing: a press on a switch, or the page as it opens. */
export type PushCause = "press" | "opening";

/* `reason` is "" when the browser failed. */
export type PushFailure =
  { cause: "opening"; reason: string } | ({ cause: "press" } & FailedPress);

/* Why the last subscribing, or the last press on a switch, failed. */
export const pushFailure = signal<PushFailure | null>(null);

/* The promise of the openPush() under way. */
export const pushOpening = signal<Promise<void> | null>(null);

/* The notices of the previous poll, null before the first. */
export const lastNotices = signal<Notice[] | null>(null);

export function permission(): NotificationPermission {
  return "Notification" in window ? Notification.permission : "default";
}

function unavailable(): string {
  return PushRules.unavailable({
    secure: window.isSecureContext,
    offered: "Notification" in window,
    permission: permission(),
    standalone: (navigator as Navigator & { standalone?: boolean }).standalone,
  });
}

function storedSwitch(name: keyof Switches): boolean {
  const value = Remembered.storedValue(SWITCH_KEYS[name]);
  return value === null ? DEFAULTS[name] : value === "on";
}

/* Only what differs from the switch's default is stored. */
export function storeSwitch(name: keyof Switches, on: boolean): void {
  const value = on === DEFAULTS[name] ? null : on ? "on" : "off";
  Remembered.storeValue(SWITCH_KEYS[name], value);
}

/* Which switches are stored as on, whatever the browser's permission is. */
export function storedSwitches(): Switches {
  return {
    needsYou: storedSwitch("needsYou"),
    turnEnded: storedSwitch("turnEnded"),
    reports: storedSwitch("reports"),
  };
}

/* Which switches are on, as the browser says at this moment. */
export function switchesOn(): Switches {
  const stored = storedSwitches();
  const allowed = !unavailable() && permission() === "granted";
  return {
    needsYou: allowed && stored.needsYou,
    turnEnded: allowed && stored.turnEnded,
    reports: allowed && stored.reports,
  };
}

/* The browser tells of no change of its permission or, in the same tab, of its storage, so this is
   called wherever one may have changed. */
export function readSwitchFacts(): void {
  const facts = { unavailable: unavailable(), on: switchesOn() };
  if (JSON.stringify(facts) !== JSON.stringify(switchFacts.peek()))
    switchFacts.value = facts;
}
