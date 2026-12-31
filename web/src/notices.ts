/* Raising the browser's notifications of a hidden page and opening what one was about.
   `rules/notification-rules.ts` decides which are due, `rules/tapped-notice.ts` where a tap
   leads. */

import { openNoticedDeploy, openSession } from "./open-session.ts";
import { openRow } from "./opened-row.ts";
import { closeSheets, drawRowValues, setNote } from "./page.tsx";
import { DEPLOYS } from "./rules/fragment.ts";
import * as MirroredItems from "./rules/mirrored-items.ts";
import * as NotificationRules from "./rules/notification-rules.ts";
import type { Notice, ShownNotice } from "./rules/notification-rules.ts";
import { placeOfView } from "./rules/places.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import { landingOf } from "./rules/tapped-notice.ts";
import type { TappedNotice } from "./rules/tapped-notice.ts";
import { found, matches } from "./search.ts";
import { POLL_MS } from "./server.ts";
import {
  controlState,
  isEnded,
  needsYou,
  reportsToRead,
  sessionOf,
  startingSessions,
  withSilenceShown,
} from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as DeploysStore from "./stores/deploys.ts";
import * as NotificationStore from "./stores/notifications.ts";
import * as Remembered from "./stores/remembered.ts";
import * as TapStore from "./stores/tap.ts";

export const SESSION_GONE =
  "Not opened: this session is no longer on the board.";
/* Longer than a poll, so that a visible page in another window has recorded what it shows. */
const SETTLE_MS = POLL_MS + 1000;
const POINTED_MS = 2000;
/* Longer than the stylesheet takes to fade the mark out. */
const FADED_MS = 1000;

/* `startedAt` is when the fetch of the board on screen began. */
export function notifyOfBoard(startedAt: number): void {
  const current = [
    ...NotificationRules.notices(
      BoardStore.sessions.value.map((session) =>
        NotificationRules.input(
          withSilenceShown(session),
          BoardStore.itemsBy.value[session.id],
        ),
      ),
    ),
    ...NotificationRules.noticesOfDeploys(
      DeploysStore.summary.value?.calls ?? [],
    ),
  ];
  const step = NotificationRules.poll({
    previous: NotificationStore.lastNotices.value,
    current,
    record: Remembered.readNotified(),
    kinds: NotificationRules.kindsOn(NotificationStore.switchesOn()),
    hidden: document.hidden,
    startedAt,
    now: Date.now(),
  });
  NotificationStore.lastNotices.value = current;
  Remembered.writeNotified(step.record);
  if (step.settle.length)
    setTimeout(() => settleNotices(step.settle), SETTLE_MS);
}

function settleNotices(waiting: Notice[]): void {
  const step = NotificationRules.settle({
    waiting,
    current: NotificationStore.lastNotices.value ?? [],
    record: Remembered.readNotified(),
    kinds: NotificationRules.kindsOn(NotificationStore.switchesOn()),
    hidden: document.hidden,
    now: Date.now(),
  });
  Remembered.writeNotified(step.record);
  step.raise.map(NotificationRules.shown).forEach(raiseNotification);
}

/* Some browsers only allow notifications from a service worker and throw here. */
function raiseNotification(notice: ShownNotice): void {
  try {
    const notification = new Notification(notice.heading, {
      body: notice.body,
      tag: notice.tag,
      silent: true,
    });
    notification.onclick = () => {
      window.focus();
      openNotified(notice);
      notification.close();
    };
  } catch (e) {}
}

/* ---------- a tap on a notification ---------- */

/* Notes a tap whose session the board on the page may not have yet. Only the last one counts. */
export function expectTap(notice: TappedNotice, byAddress = false): void {
  TapStore.awaited.value = { notice, byAddress, readerMoved: false };
}

/* A reader who has begun to do something else is not scrolled away from it. */
export function followReader(): void {
  const moved = () => {
    const tap = TapStore.awaited.value;
    if (tap) TapStore.awaited.value = { ...tap, readerMoved: true };
  };
  for (const type of ["wheel", "touchmove", "pointerdown", "keydown"])
    window.addEventListener(type, moved, { capture: true, passive: true });
}

export function openNotified(notice: TappedNotice): void {
  expectTap(notice);
  landTap(notice);
}

/* Opens what the notification was about, unless the tap is no longer awaited. Every tap ends here,
   and only once. */
export function landTap(notice: TappedNotice): void {
  const tap = TapStore.awaited.value;
  if (tap?.notice !== notice) return;
  TapStore.awaited.value = null;
  if (notice.sid === DEPLOYS) {
    closeSheets();
    openNoticedDeploy(notice.item);
    return;
  }
  const landing = landingOf({
    notice,
    readerMoved: tap.readerMoved,
    sessions: [...BoardStore.sessions.value, ...startingSessions()],
    moved: BoardStore.moved.value,
    waiting: noticedOnPage,
    hasControl: (sid) => {
      const session = sessionOf(sid);
      return !!session && controlState(session) === "live";
    },
  });
  if (!landing) {
    if (!tap.byAddress) {
      closeSheets();
      setNote(SESSION_GONE);
    }
    return;
  }
  const { sid, view, jump } = landing;
  const key = jump?.item ? SessionFollow.itemKey(sid, jump.item) : null;
  if (jump) TapStore.landing.value = { sid, key };
  if (key !== null) pointAt(key);
  try {
    closeSheets();
    openSession(sid, view ? placeOfView(view) : undefined);
  } finally {
    TapStore.landing.value = null;
  }
  if (key !== null) openRow({ sid, kind: "item", key }, { by: "notice" });
}

function openMirrored(session: ListedSession) {
  return MirroredItems.open(session, isEnded(session));
}

/* What waits for the user in the session or is theirs to read, and is not hidden by the search. */
function noticedOnPage(sid: string): string[] {
  const session = sessionOf(sid);
  if (!session) return [];
  return [
    ...needsYou(session).filter(matches),
    ...reportsToRead(session).filter(matches),
    ...openMirrored(session).filter((item) =>
      found(MirroredItems.searchText(item)),
    ),
  ].map(({ id }) => id);
}

/* Marks a row for a moment. */
function pointAt(key: string): void {
  const pointed = { key };
  TapStore.pointedAt.value = pointed;
  setTimeout(() => {
    const fading = { key, fading: true as const };
    if (!replacePointed(pointed, fading)) return;
    setTimeout(() => replacePointed(fading, null), FADED_MS);
  }, POINTED_MS);
}

/* Does nothing where another row has been marked since. */
function replacePointed(
  from: TapStore.PointedRow,
  to: TapStore.PointedRow | null,
): boolean {
  if (TapStore.pointedAt.value !== from) return false;
  TapStore.pointedAt.value = to;
  drawRowValues();
  return true;
}
