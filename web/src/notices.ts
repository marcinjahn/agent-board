/* Raising the browser's notifications of a hidden page and opening what one was about.
   `rules/notification-rules.ts` decides which are due. */

import { pageScript } from "./page-script.ts";
import { setNote } from "./page.tsx";
import * as MirroredItems from "./rules/mirrored-items.ts";
import * as NotificationRules from "./rules/notification-rules.ts";
import type { Notice, ShownNotice } from "./rules/notification-rules.ts";
import type { View } from "./rules/page-layout.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import { POLL_MS } from "./server.ts";
import { controlState, isEnded, needsYou, sessionOf } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import { drop } from "./stores/keyed.ts";
import * as NotificationStore from "./stores/notifications.ts";
import * as Remembered from "./stores/remembered.ts";
import * as RowStore from "./stores/rows.ts";

export const SESSION_GONE = "Not opened: this session is no longer on the board.";
/* Longer than a poll, so that a visible page in another window has recorded what it shows. */
const SETTLE_MS = POLL_MS + 1000;

/* `startedAt` is when the fetch of the board on screen began. */
export function notifyOfBoard(startedAt: number): void {
  const current = NotificationRules.notices(
    BoardStore.sessions.value.map((session) =>
      NotificationRules.input(session, BoardStore.itemsBy.value[session.id]),
    ),
  );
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
  if (step.settle.length) setTimeout(() => settleNotices(step.settle), SETTLE_MS);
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
    const notification = new Notification(notice.title, {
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

/* The session a notification was about, which may have a new sid since. */
export function openNotified({ sid, view }: { sid: string; view: View | null }): void {
  const session =
    sessionOf(sid) ??
    sessionOf(SessionFollow.target(sid, BoardStore.sessions.value, BoardStore.moved.value));
  if (!session) {
    setNote(SESSION_GONE);
    return;
  }
  RowStore.itemsFolded.value = false;
  [...needsYou(session), ...MirroredItems.open(session, isEnded(session))].forEach(({ id }) =>
    drop(RowStore.folded, SessionFollow.itemKey(session.id, id)),
  );
  /* A session that cannot be controlled has no Control view to go to. */
  const shown = controlState(session) === "live" ? view : null;
  pageScript().openSession(session.id, shown ?? undefined);
}
