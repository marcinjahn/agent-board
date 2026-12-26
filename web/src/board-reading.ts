/* Reading the board from the server, again and again, and taking what it says into the stores. */

import { showNeedsYouCount } from "./needs-you.ts";
import { notifyOfBoard, openNotified } from "./notices.ts";
import { pageScript } from "./page-script.ts";
import { setNote } from "./page.tsx";
import type { BoardReply, UnreadableBoard } from "./payloads.ts";
import { str } from "./rules/notification-rules.ts";
import type { View } from "./rules/page-layout.ts";
import { keepPlace } from "./place.ts";
import { requestRedraw } from "./redraw.ts";
import { askForDetails, reviewDetails } from "./view-details.ts";
import * as PushRules from "./rules/push-rules.ts";
import {
  addressKnown,
  chooseSession,
  followSession,
  followStarting,
  forgetViewsOfOtherSessions,
  readItems,
  readStartingShown,
  showAddressed,
  startingSession,
} from "./selected-session.ts";
import { POLL_MS, request, startingName } from "./server.ts";
import { needsYouCount, sessionOf, startingListed } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import type { UnreadableSession } from "./stores/board.ts";
import * as EndingStore from "./stores/ending.ts";
import { drop, put } from "./stores/keyed.ts";
import * as NotificationStore from "./stores/notifications.ts";
import * as Remembered from "./stores/remembered.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as StartFormStore from "./stores/start-form.ts";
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
      if (!BoardStore.offline.value) askForDetails();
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
      showBoard(overtaken ? BoardStore.shownBoard.value : answer, settle);
      followStarting(null);
      showNeedsYouCount(needsYouCount());
      notifyOfBoard(startedAt);
    });
}

function showBoard(text: string, settle?: () => void): void {
  const changed = text !== BoardStore.shownBoard.value || !!SelectionStore.held.value;
  if (!changed && !settle && !BoardStore.offline.value) return;
  keepPlace(() => {
    if (BoardStore.offline.value) {
      BoardStore.offline.value = false;
      setNote("");
    }
    if (changed) {
      BoardStore.shownBoard.value = text;
      applyBoard(JSON.parse(text));
    }
    if (settle) settle();
    if (changed || settle) requestRedraw();
  });
}

/* Follows the address when the user or the system changes it. The system can open a notification's
   address in a page that was suspended before the session began. */
export function followAddress(): void {
  window.addEventListener("hashchange", () => {
    if (BoardStore.phase.value !== "ready") return;
    if (addressKnown()) {
      showAddressed();
      return;
    }
    refresh()
      .catch(() => {})
      .then(showAddressed);
  });
}

/* Opens what a tapped push notification names. A page that was suspended may not know the session
   yet, so the board is read first. */
export function openTappedNotice(notice: { sid: string; view: View | null }): void {
  refresh()
    .catch(() => {})
    .then(() => openNotified(notice));
}

/* ---------- taking a board in ---------- */

/* Takes the board into the state; drawing it is up to the caller. */
function applyBoard(board: Pick<BoardReply, "sessions"> & Partial<BoardReply>): void {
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
    board.moved && typeof board.moved === "object" && !Array.isArray(board.moved)
      ? board.moved
      : {};
  followSession(true);
  forgetViewsOfOtherSessions();
  forgetTerminalEnd();
  forgetStartingEnds();
  forgetStartsMade();
  chooseSession();
  readItems();
  reviewDetails();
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
  if (!sessionOf(TerminalStore.terminalEnded.value)?.live) TerminalStore.terminalEnded.value = null;
}

function forgetStartingEnds(): void {
  Object.keys(EndingStore.endRequests.value).forEach((sid) => {
    if (startingName(sid) !== null && !startingListed(sid)) drop(EndingStore.endRequests, sid);
  });
}

function forgetStartsMade(): void {
  Object.keys(StartFormStore.startsMade.value).forEach((id) => {
    if (!sessionOf(id)) drop(StartFormStore.startsMade, id);
  });
}
