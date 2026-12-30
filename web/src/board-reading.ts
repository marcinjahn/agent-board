/* Reading the board from the server, again and again, and taking what it says into the stores. */

import { hashTarget, takeAddressedItem } from "./address.ts";
import { followDeploys, readDeploys } from "./deploys-reading.ts";
import { showNeedsYouCount } from "./needs-you.ts";
import { expectTap, landTap, notifyOfBoard } from "./notices.ts";
import { leaveSession } from "./open-session.ts";
import { dropEntry } from "./opened-deploy.ts";
import {
  isReturning,
  settleReturn,
  takeArrival,
  takeNewEntry,
  takeOverlaysLeft,
  tellHistory,
} from "./page-history.ts";
import { closeOverlays, closeSheets, hideStartForm, setNote } from "./page.tsx";
import type {
  BoardReply,
  DeploysSummary,
  UnreadableBoard,
} from "./payloads.ts";
import { keepPlace } from "./place.ts";
import { requestRedraw } from "./redraw.ts";
import type { Address } from "./rules/fragment.ts";
import { askedAgain } from "./rules/item-groups.ts";
import { handedBack } from "./rules/item-rules.ts";
import { isOpen, str } from "./rules/notification-rules.ts";
import {
  isSilenced,
  pauseOf,
  pauseStanding,
} from "./rules/paused-and-silenced.ts";
import { endedBy } from "./rules/pending-change.ts";
import { viewOf } from "./rules/places.ts";
import { itemKey } from "./rules/session-follow.ts";
import { askForDetails, reviewDetails } from "./view-details.ts";
import * as PushRules from "./rules/push-rules.ts";
import type { TappedNotice } from "./rules/tapped-notice.ts";
import {
  addressKnown,
  addressShown,
  chooseSession,
  followSession,
  followStarting,
  forgetViewsOfOtherSessions,
  readItems,
  readStartingShown,
  showAddressed,
  startingSession,
} from "./selected-session.ts";
import { followMovedMessages, followSent } from "./sent-messages.ts";
import { POLL_MS, request, startingName } from "./server.ts";
import { readSessionControls } from "./session-controls.ts";
import { needsYouCount, sessionOf, startingListed } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import type { UnreadableSession } from "./stores/board.ts";
import * as DeploysStore from "./stores/deploys.ts";
import * as EndingStore from "./stores/ending.ts";
import { drop, put } from "./stores/keyed.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as NotificationStore from "./stores/notifications.ts";
import * as Remembered from "./stores/remembered.ts";
import * as RowStore from "./stores/rows.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as ControlsStore from "./stores/session-controls.ts";
import * as StartFormStore from "./stores/start-form.ts";
import * as TapStore from "./stores/tap.ts";
import * as TerminalStore from "./stores/terminal.ts";

/* ---------- asking ---------- */

export function startPolling(): void {
  poll();
  setInterval(poll, POLL_MS);
}

export function poll(): void {
  if (BoardStore.polling.value) return;
  BoardStore.polling.value = true;
  refresh()
    .catch(() => {
      showNeedsYouCount(0);
      if (BoardStore.offline.value) return;
      BoardStore.offline.value = true;
      setNote(
        "The board server is not running. Start it with: systemctl --user start agent-board.service",
      );
    })
    .then(() => {
      BoardStore.polling.value = false;
      BoardStore.detailsFailed.value = Object.create(null);
      if (!BoardStore.offline.value) {
        askForDetails();
        readSessionControls();
        followDeploys();
      }
      NotificationStore.readSwitchFacts();
    });
}

/* Reads the board and draws it if it changed. `settle`, if given, is a change of the page's own
   that waits for this board: it is made once the board is read and drawn together with it. */
export function refresh(settle?: () => void): Promise<void> {
  const startedAt = Date.now();
  const read = ++BoardStore.reads.value;
  const query = PushRules.boardQuery(
    Remembered.storedValue(Remembered.PUSH_DEVICE_KEY),
    document.visibilityState === "visible",
  );
  return request("api/board" + query)
    .then((response) => {
      if (!response.ok) throw new Error("HTTP " + response.status);
      return response.text();
    })
    .then((answer) => {
      /* An answer overtaken by that of a later read is out of date. */
      const overtaken = read < BoardStore.shownRead.value;
      if (!overtaken) BoardStore.shownRead.value = read;
      /* For a browser that did not say it had gone back. */
      closeWhatWasLeft();
      const opening = BoardStore.phase.value === "loading";
      if (opening) takeAddressedItem();
      showBoard(overtaken ? BoardStore.shownBoard.value : answer, settle);
      /* Of an unchanged board too: that it is a newer one can end a message. */
      followSent(BoardStore.sessions.value, BoardStore.shownRead.value);
      if (opening) landAddressed();
      followStarting(null);
      showNeedsYouCount(needsYouCount());
      notifyOfBoard(startedAt);
    });
}

function showBoard(text: string, settle?: () => void): void {
  const changed =
    text !== BoardStore.shownBoard.value || !!SelectionStore.held.value;
  const ended = Object.entries(RowStore.pending.value).filter(([, change]) =>
    endedBy(change, BoardStore.shownRead.value),
  );
  const endedTags = Object.entries(RowStore.pendingTags.value).filter(
    ([, change]) => endedBy(change, BoardStore.shownRead.value),
  );
  const endedSilences = Object.entries(RowStore.pendingSilences.value).filter(
    ([, change]) => endedBy(change, BoardStore.shownRead.value),
  );
  const settled =
    ended.length > 0 || endedTags.length > 0 || endedSilences.length > 0;
  if (!changed && !settle && !settled && !BoardStore.offline.value) return;
  keepPlace(() => {
    for (const [key] of ended) drop(RowStore.pending, key);
    for (const [sid] of endedTags) drop(RowStore.pendingTags, sid);
    for (const [sid] of endedSilences) drop(RowStore.pendingSilences, sid);
    if (BoardStore.offline.value) {
      BoardStore.offline.value = false;
      setNote("");
    }
    if (changed) {
      BoardStore.shownBoard.value = text;
      applyBoard(JSON.parse(text));
    } else if (ended.length) readItems();
    if (settle) settle();
    if (changed || settle || settled) requestRedraw();
  });
}

/* Follows the address and the history when the user or the system changes them. A browser may raise
   one of the two events or both. */
export function followAddress(): void {
  expectAddressed(hashTarget());
  window.addEventListener("popstate", arrive);
  window.addEventListener("hashchange", arrive);
}

function arrive(): void {
  if (takeNewEntry()) return showNewAddress();
  closeWhatWasLeft();
  if (!isReturning()) showEntry();
}

function closeWhatWasLeft(): void {
  settleReturn();
  if (!isReturning()) closeOverlays(takeOverlaysLeft());
}

/* The session of a new address that the board is being read for, as the page does not know it. */
let sessionAsked: string | null = null;

/* The system can open a notification's address in a page that was suspended before the session
   began. */
function showNewAddress(): void {
  dropEntry();
  closeSheets();
  hideStartForm();
  if (BoardStore.phase.value !== "ready") {
    expectAddressed(hashTarget());
    return;
  }
  const tapped = takeAddressedItem();
  expectAddressed(tapped);
  const known = addressKnown();
  if (known) showAddressed();
  if (known && !tapped) return;
  const asked = known ? null : (hashTarget()?.sid ?? null);
  sessionAsked = asked;
  refresh()
    .catch(() => {})
    .then(() => {
      if (sessionAsked === asked) sessionAsked = null;
      if (!known) showAddressed();
      landAddressed();
    });
}

/* Brings the page to the entry that the user went back or forward to. Unlike a new address, it lands
   on no item. */
function showEntry(): void {
  /* Showing the entry may change its address. */
  const arrival = takeArrival();
  const asking = sessionAsked !== null && hashTarget()?.sid === sessionAsked;
  if (BoardStore.phase.value === "ready" && !asking) {
    const left = takeAddressedItem();
    const shown = addressShown();
    if (left || !shown) TapStore.awaited.value = null;
    if (!shown) {
      if (LayoutStore.arrangement.value === "phone" && !hashTarget())
        leaveSession();
      else showAddressed();
    }
  }
  tellHistory(arrival);
}

/* Awaits the item of an address; an address without one ends the wait for any other. */
function expectAddressed(target: Address | null): void {
  if (target && target.sid !== null && target.item !== null)
    expectTap(
      { sid: target.sid, view: viewOf(target.place), item: target.item },
      true,
    );
  else TapStore.awaited.value = null;
}

function landAddressed(): void {
  const tap = TapStore.awaited.value;
  if (tap?.byAddress) landTap(tap.notice);
}

/* Opens what a tapped push notification names. A page that was suspended may not know the session
   yet, so the board is read first. */
export function openTappedNotice(notice: TappedNotice): void {
  expectTap(notice);
  refresh()
    .catch(() => {})
    .then(() => landTap(notice));
}

/* ---------- taking a board in ---------- */

/* Takes the board into the state; drawing it is up to the caller. */
function applyBoard(
  board: Pick<BoardReply, "sessions"> & Partial<BoardReply>,
): void {
  const itemsBefore = BoardStore.itemsBy.value;
  BoardStore.itemsBy.value = {};
  BoardStore.sessions.value = [
    ...board.sessions
      .map((session) => {
        put(BoardStore.itemsBy, session.id, session.items);
        return session;
      })
      .sort((a, b) => str(b.updatedAt).localeCompare(str(a.updatedAt))),
    ...(board.unreadable || []).map(unreadableSession),
  ];
  BoardStore.starting.value = (board.starting || []).map(startingSession);
  readStartingShown();
  BoardStore.phase.value = "ready";
  BoardStore.images.value = board.images || null;
  BoardStore.command.value = str(board.command);
  BoardStore.moved.value =
    board.moved &&
    typeof board.moved === "object" &&
    !Array.isArray(board.moved)
      ? board.moved
      : {};
  takeDeploysSummary(board.deploys ?? null);
  followSession(true);
  followMovedMessages(BoardStore.sessions.value, BoardStore.moved.value);
  forgetViewsOfOtherSessions();
  forgetTerminalEnd();
  forgetStartingEnds();
  forgetEndErrors();
  forgetPressOutcomes();
  forgetSilenceFailures();
  forgetStartsMade();
  forgetDismissals();
  noteAskedAgain(itemsBefore);
  chooseSession();
  readItems();
  reviewDetails();
}

/* Another stamp than the last one says that the queue on screen is out of date. */
function takeDeploysSummary(summary: DeploysSummary | null): void {
  const stamp = DeploysStore.summary.value?.stamp;
  DeploysStore.summary.value = summary;
  if (DeploysStore.chosen.value && summary && summary.stamp !== stamp)
    void readDeploys();
}

/* A board the server could not read stays in view as a session of its own, which says so. */
function unreadableSession(broken: UnreadableBoard): UnreadableSession {
  put(BoardStore.itemsBy, broken.id, []);
  return {
    id: broken.id,
    displayedTitle: "Unreadable board",
    live: broken.live,
    unreadable: str(broken.error) || "The server could not read it.",
    items: [],
  };
}

function forgetTerminalEnd(): void {
  if (!sessionOf(TerminalStore.terminalEnded.value)?.live)
    TerminalStore.terminalEnded.value = null;
}

function forgetStartingEnds(): void {
  Object.keys(EndingStore.endRequests.value).forEach((sid) => {
    if (startingName(sid) !== null && !startingListed(sid))
      drop(EndingStore.endRequests, sid);
  });
}

/* Also for a session that ended and stays listed: resumed later, it must not show an old failure. A
   pause that is left of it can still be given up, and a failure of that is of no use either once the
   session is live again. */
function forgetEndErrors(): void {
  const errors = Object.entries(EndingStore.endErrors.value);
  for (const [sid, { live }] of errors) {
    const session = sessionOf(sid);
    const canBeEnded = session && (session.live || pauseOf(session));
    if (!canBeEnded || !!session.live !== live)
      drop(EndingStore.endErrors, sid);
  }
}

/* What became of a press is of no use once the session stands otherwise than it did then. */
function forgetPressOutcomes(): void {
  const outcomes = Object.entries(ControlsStore.pressOutcomes.value);
  for (const [sid, { standing }] of outcomes) {
    const session = sessionOf(sid);
    if (!session || pauseStanding(session) !== standing)
      drop(ControlsStore.pressOutcomes, sid);
  }
}

/* The same for a silence that was not saved, which a change of the silence itself outdates as well. */
function forgetSilenceFailures(): void {
  const failures = Object.entries(ControlsStore.silencesFailed.value);
  for (const [sid, { noted }] of failures) {
    const session = sessionOf(sid);
    const holds =
      session &&
      (!noted ||
        (pauseStanding(session) === noted.standing &&
          isSilenced(session) === noted.silenced));
    if (!holds) drop(ControlsStore.silencesFailed, sid);
  }
}

/* A dismissal has done its work once the board no longer has the notice. */
function forgetDismissals(): void {
  Object.keys(RowStore.noticesDismissed.value).forEach((sid) => {
    if (!sessionOf(sid)?.windowNotice) drop(RowStore.noticesDismissed, sid);
  });
}

/* Compares the items of the board just taken in with those `before` them. What is noted of an item
   holds until the user has given something on it again, or it is closed or gone. */
function noteAskedAgain(before: typeof BoardStore.itemsBy.value): void {
  const noted: Record<string, true> = {};
  for (const [sid, items] of Object.entries(BoardStore.itemsBy.value)) {
    const was = new Map((before[sid] ?? []).map((item) => [item.id, item]));
    for (const item of items) {
      const key = itemKey(sid, item.id);
      const last = was.get(item.id);
      const stillNoted =
        !!RowStore.askedAgain.value[key] && isOpen(item) && !handedBack(item);
      if (stillNoted || (last && askedAgain(last, item))) noted[key] = true;
    }
  }
  RowStore.askedAgain.value = noted;
}

function forgetStartsMade(): void {
  Object.keys(StartFormStore.startsMade.value).forEach((id) => {
    if (!sessionOf(id)) drop(StartFormStore.startsMade, id);
  });
}
