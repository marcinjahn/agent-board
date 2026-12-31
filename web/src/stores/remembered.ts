/* What the browser remembers of the page from one visit to the next, and the only way to the
   browser's storage. */

import { signal } from "@preact/signals";

import type { NoticeRecord } from "../rules/notification-rules.ts";
import { carryOver } from "../rules/storage-carry-over.ts";
import type { FoldMemory } from "../views.ts";

export const NOTIFY_PREF_KEY = "agent-board.browser-notifications";
export const TURN_NOTIFY_PREF_KEY = "agent-board.turn-notifications";
export const REPORT_NOTIFY_PREF_KEY = "agent-board.report-notifications";
export const NOTIFIED_KEY = "agent-board.notified";
/* The id the host gave this browser when a tap subscribed it to push notifications. */
export const PUSH_DEVICE_KEY = "agent-board.push-device";
/* The page build this window reloaded for last. */
export const RELOADED_FOR_KEY = "agent-board.reloaded-for";
const VIEWS_KEY = "agent-board.views";
export const TERMINAL_KEY = "agent-board.terminal";
export const SESSIONS_PANE_KEY = "agent-board.sessions-pane";
export const PAUSE_TARGET_KEY = "agent-board.pause-target";

/* The user closed the Control view of the side-by-side layout. */
export const terminalClosed = signal(false);

/* The user closed the sessions list of the side-by-side layout. */
export const sessionsClosed = signal(false);

/* A view's name to the memory of its folds, see changeFold(). */
export const folds = signal<Record<string, FoldMemory>>(Object.create(null));

/* The sessions list's width, or null for its default. */
export const storedSessionsWidth = signal<number | null>(null);

/* The Overview half's share of the two halves' width, or null for its default. */
export const storedSplit = signal<number | null>(null);

/* A browser may refuse storage altogether; that reads as nothing stored. */
export function storedValue(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch (e) {
    return null;
  }
}

export function storeValue(key: string, value: string | null): void {
  try {
    if (value === null) window.localStorage.removeItem(key);
    else window.localStorage.setItem(key, value);
  } catch (e) {}
}

/* As the two above, for what only this window remembers, over its reloads and until it closes. */
export function windowValue(key: string): string | null {
  try {
    return window.sessionStorage.getItem(key);
  } catch (e) {
    return null;
  }
}

export function storeWindowValue(key: string, value: string | null): void {
  try {
    if (value === null) window.sessionStorage.removeItem(key);
    else window.sessionStorage.setItem(key, value);
  } catch (e) {}
}

/* Ahead of everything that reads a stored value. */
carryOver(storedValue, storeValue);

/* Maps a sid to "control"; a session without an entry opens in the Overview. A starting
   session has only the place of its Control view and gets no entry. */
export function rememberedViews(): Record<string, unknown> {
  try {
    const views = JSON.parse(String(storedValue(VIEWS_KEY)));
    return views && typeof views === "object" && !Array.isArray(views)
      ? views
      : {};
  } catch (e) {
    return {};
  }
}

export function storeViews(views: Record<string, unknown>): void {
  storeValue(
    VIEWS_KEY,
    Object.keys(views).length ? JSON.stringify(views) : null,
  );
}

/* Key of a notice -> when a tab entered it, shared by every tab of the origin. */
export function readNotified(): NoticeRecord {
  const record: NoticeRecord = Object.create(null);
  try {
    const stored = JSON.parse(String(storedValue(NOTIFIED_KEY)));
    if (stored && typeof stored === "object" && !Array.isArray(stored)) {
      Object.keys(stored).forEach(function (key) {
        record[key] = stored[key];
      });
    }
  } catch (e) {}
  return record;
}

/* NotificationRules gives no record where there is nothing to write. */
export function writeNotified(record: NoticeRecord | null): void {
  if (record) storeValue(NOTIFIED_KEY, JSON.stringify(record));
}
