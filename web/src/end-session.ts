/* Ending a session from its End session control. */

import { refresh } from "./board-reading.ts";
import {
  endControlHasFocus,
  focusEndControl,
} from "./components/end-control.tsx";
import type { EndSnapshot } from "./components/end-control.tsx";
import type { MenuSnapshot } from "./components/session-menu.tsx";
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
  startingOver,
} from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as EndingStore from "./stores/ending.ts";
import { drop, put } from "./stores/keyed.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as TerminalStore from "./stores/terminal.ts";

const CONFIRM_MS = 5000;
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

export function askToEnd(sid: string): void {
  confirmEnd(sid);
  showEndControl();
}

export function takeBackEnd(): void {
  confirmEnd(null);
  showEndControl();
}

export async function endSession(sid: string): Promise<void> {
  const starting = startingName(sid) !== null;
  let accepted = false;
  confirmEnd(null);
  EndingStore.endError.value = null;
  put(EndingStore.endRequests, sid, {});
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
    else if (!reply.ok && !uncontrollable && !gone)
      EndingStore.endError.value = {
        sid,
        reason:
          "Could not end this session: " + (error || "HTTP " + reply.status),
      };
    /* A refresh that fails is for the poll to report. */
    await refresh().catch(() => {});
  } else {
    EndingStore.endError.value = {
      sid,
      reason: "Could not reach the board. Try again.",
    };
  }
  if (starting && accepted) awaitStartingEnd(sid);
  else drop(EndingStore.endRequests, sid);
  requestRedraw();
}

/* The board says nothing about the ending of a starting session: the session leaves the board
   once it has ended, and stays listed when the ending failed. */
function awaitStartingEnd(sid: string): void {
  const request = EndingStore.endRequests.value[sid];
  if (!request) return;
  setTimeout(() => {
    if (EndingStore.endRequests.value[sid] !== request) return;
    drop(EndingStore.endRequests, sid);
    if (SelectionStore.sid.value === sid)
      EndingStore.endError.value = {
        sid,
        reason: "Could not end this session: it is still running",
      };
    requestRedraw();
  }, STARTING_END_MS);
}

function endReason(session: ListedSession): string {
  const error = EndingStore.endError.value;
  if (error?.sid === session.id) return error.reason;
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
  const focused = endControlHasFocus();
  if (!drawMenu(readMenu(end))) return () => {};
  drawControl({ ending: end?.stage === "ending", inputs: inputsNow() });
  return () => {
    if (focused) focusEndControl();
    rescaleTerminalSoon();
  };
}

function readMenu(end: EndSnapshot | null): MenuSnapshot | null {
  const session =
    BoardStore.phase.value === "ready" ? currentSession() : undefined;
  return session ? { sid: session.id, usable: controlLive(), end } : null;
}

/* Forgets what was asked or failed for another session, and a failure once a new end is under
   way. */
function readEnd(session: ListedSession | null): EndSnapshot | null {
  const sid = session?.id ?? null;
  if (EndingStore.endConfirm.value !== sid) confirmEnd(null);
  if (EndingStore.endError.value && EndingStore.endError.value.sid !== sid)
    EndingStore.endError.value = null;
  if (!session) return null;
  const stage = endStage(session);
  if (stage === "ending") EndingStore.endError.value = null;
  return {
    sid: session.id,
    stage,
    title: displayedTitle(session),
    reason: stage === "ending" ? "" : endReason(session),
  };
}
