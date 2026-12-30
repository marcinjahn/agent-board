/* Ending a session from its End session control, and drawing the session's menu that holds it. */

import { refresh } from "./board-reading.ts";
import {
  archiveControlHasFocus,
  focusArchiveControl,
} from "./components/archive-control.tsx";
import type { ArchiveSnapshot } from "./components/archive-control.tsx";
import {
  endControlHasFocus,
  focusEndControl,
} from "./components/end-control.tsx";
import type { EndSnapshot } from "./components/end-control.tsx";
import type { MenuSnapshot } from "./components/session-menu.tsx";
import {
  focusTagControl,
  tagControlHasFocus,
} from "./components/tag-control.tsx";
import type { TagSnapshot } from "./components/tag-control.tsx";
import { inputsNow, rescaleTerminalSoon } from "./control-view.ts";
import { drawControl, drawMenu, drawTogether } from "./page.tsx";
import type { Refusal } from "./payloads.ts";
import { keepPlace } from "./place.ts";
import { requestRedraw } from "./redraw.ts";
import { str } from "./rules/notification-rules.ts";
import { sendForReply, sessionPath, startingName } from "./server.ts";
import {
  controlLive,
  currentSession,
  displayedTitle,
  endStage,
  sessionOf,
  startingOver,
  tagShown,
} from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as EndingStore from "./stores/ending.ts";
import { drop, put } from "./stores/keyed.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as TerminalStore from "./stores/terminal.ts";

/* How long a question about a session, or about all of them, stands without an answer. */
export const CONFIRM_MS = 5000;
/* Longer than the board server's grace period and forced stage together. */
const STARTING_END_MS = 20000;

/* The session whose End session control the page offers: the one on screen, in whatever view, while
   it is live. */
function endControlSession(): ListedSession | null {
  const session = controlLive() ? currentSession() : undefined;
  return session && !startingOver(session.id) ? session : null;
}

/* The confirmation falls back by itself, so a tap meant for another moment cannot end a
   session. */
export function confirmEnd(sid: string | null): void {
  clearTimeout(EndingStore.endConfirmTimer.value);
  EndingStore.endConfirm.value = sid;
  if (!sid) return;
  EndingStore.endConfirmTimer.value = window.setTimeout(() => {
    if (EndingStore.endConfirm.value !== sid) return;
    EndingStore.endConfirm.value = null;
    showEndControl();
  }, CONFIRM_MS);
}

/* The menu asks one question at a time. */
export function askToEnd(sid: string): void {
  SelectionStore.confirmArchive.value = null;
  SelectionStore.archiveFailed.value = null;
  confirmEnd(sid);
  showEndControl();
}

export function takeBackEnd(): void {
  confirmEnd(null);
  showEndControl();
}

export async function endSession(sid: string): Promise<void> {
  const starting = startingName(sid) !== null;
  const request = {};
  let accepted = false;
  confirmEnd(null);
  forgetEndError(sid);
  put(EndingStore.endRequests, sid, request);
  showEndControl();
  requestRedraw();
  const reply = await sendForReply(sessionPath(sid) + "/ending", {}).catch(
    () => null,
  );
  if (reply) {
    accepted = reply.ok;
    const error = str((reply.body as Partial<Refusal> | null)?.error);
    const refused = reply.status === 409 ? error : "";
    const uncontrollable = refused === "this session is not controllable";
    /* No longer a starting session: the refreshed board shows what became of it. */
    const gone = starting && reply.status === 404;
    if (refused === "this session has ended")
      TerminalStore.terminalEnded.value = sid;
    else if (!reply.ok && !uncontrollable && !gone) {
      /* Before the refresh: a draw with the request standing forgets the reason. */
      dropEndRequest(sid, request);
      setEndError(
        sid,
        "Could not end this session: " + (error || "HTTP " + reply.status),
      );
    }
    /* A refresh that fails is for the poll to report. */
    await refresh().catch(() => {});
  } else {
    setEndError(sid, "Could not reach the board. Try again.");
  }
  if (starting && accepted) awaitStartingEnd(sid);
  else dropEndRequest(sid, request);
  requestRedraw();
}

/* A new try may have put its own request in the place of this one. */
function dropEndRequest(sid: string, request: object): void {
  if (EndingStore.endRequests.value[sid] === request)
    drop(EndingStore.endRequests, sid);
}

/* The board says nothing about the ending of a starting session: the session leaves the board
   once it has ended, and stays listed when the ending failed. */
function awaitStartingEnd(sid: string): void {
  const request = EndingStore.endRequests.value[sid];
  if (!request) return;
  setTimeout(() => {
    if (EndingStore.endRequests.value[sid] !== request) return;
    drop(EndingStore.endRequests, sid);
    setEndError(sid, "Could not end this session: it is still running");
    requestRedraw();
  }, STARTING_END_MS);
}

/* A session that is over gets no reason: it would show once the session is resumed. */
function setEndError(sid: string, reason: string): void {
  if (sessionOf(sid)?.live) put(EndingStore.endErrors, sid, reason);
}

function forgetEndError(sid: string): void {
  if (EndingStore.endErrors.value[sid]) drop(EndingStore.endErrors, sid);
}

function endReason(session: ListedSession): string {
  const error = EndingStore.endErrors.value[session.id];
  if (error) return error;
  return session.ending?.state === "failed"
    ? "Could not end this session: " + str(session.ending.reason)
    : "";
}

/* Brings the control up to date before it returns. The note of a failure moves the lists. */
function showEndControl(): void {
  keepPlace(() => {
    const settle = drawTogether(drawEndControl);
    settle();
  });
}

/* Draws the menu of the session on screen with the control in it, and what the other parts say of
   the end. Gives what is to follow once it is drawn. */
export function drawEndControl(): () => void {
  const end = readEnd(endControlSession());
  const refocus = keptMenuFocus();
  if (!drawMenu(readMenu(end))) return () => {};
  drawControl({ ending: end?.stage === "ending", inputs: inputsNow() });
  return () => {
    refocus();
    rescaleTerminalSoon();
  };
}

/* To be called before a draw of the menu, which gives a control new buttons; what it returns, after,
   keeps the focus on that control. */
function keptMenuFocus(): () => void {
  if (endControlHasFocus()) return focusEndControl;
  if (archiveControlHasFocus()) return focusArchiveControl;
  if (tagControlHasFocus()) return focusTagControl;
  return () => {};
}

function readMenu(end: EndSnapshot | null): MenuSnapshot | null {
  const session =
    BoardStore.phase.value === "ready" ? currentSession() : undefined;
  if (!session) return null;
  const live = controlLive();
  const archive = readArchive(session);
  return {
    sid: session.id,
    title: displayedTitle(session),
    usable: live || !!archive,
    live,
    end,
    archive,
    tag: readTag(session),
  };
}

/* Without a board that can be read there is nothing to keep the tag. */
function readTag(session: ListedSession): TagSnapshot | null {
  if (session.starting || session.unreadable) return null;
  return {
    sid: session.id,
    chosen: tagShown(session),
    failed: SelectionStore.tagFailed.value === session.id,
  };
}

/* A starting session and one whose board cannot be read show no items and cannot be archived. */
function readArchive(session: ListedSession): ArchiveSnapshot | null {
  if (session.starting || session.unreadable) return null;
  const sid = session.id;
  return {
    sid,
    confirming: SelectionStore.confirmArchive.value === sid,
    failed: SelectionStore.archiveFailed.value === sid,
  };
}

/* Forgets what was asked for another session, and the failure of this one once a new end of it is
   under way. */
function readEnd(session: ListedSession | null): EndSnapshot | null {
  const sid = session?.id ?? null;
  if (EndingStore.endConfirm.value !== sid) confirmEnd(null);
  if (!session) return null;
  const stage = endStage(session);
  if (stage === "ending") forgetEndError(session.id);
  return {
    sid: session.id,
    stage,
    title: displayedTitle(session),
    reason: stage === "ending" ? "" : endReason(session),
  };
}
