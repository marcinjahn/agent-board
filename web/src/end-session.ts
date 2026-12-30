/* Ending a session from its End session control, and drawing the session's menu that holds it. */

import { refresh } from "./board-reading.ts";
import {
  archiveControlHasFocus,
  focusArchiveControl,
} from "./components/archive-control.tsx";
import type { ArchiveSnapshot } from "./components/archive-control.tsx";
import type { AttachSnapshot } from "./components/attach-control.tsx";
import {
  endControlHasFocus,
  focusEndControl,
} from "./components/end-control.tsx";
import type { EndSnapshot } from "./components/end-control.tsx";
import {
  focusPauseControl,
  pauseControlHasFocus,
} from "./components/pause-control.tsx";
import type { PauseEntry, PauseSnapshot } from "./components/pause-control.tsx";
import type { MenuSnapshot } from "./components/session-menu.tsx";
import {
  focusSessionIdControl,
  sessionIdControlHasFocus,
} from "./components/session-id-control.tsx";
import {
  focusTagControl,
  tagControlHasFocus,
} from "./components/tag-control.tsx";
import type { TagSnapshot } from "./components/tag-control.tsx";
import { inputsNow, rescaleTerminalSoon } from "./control-view.ts";
import { hostReached } from "./host-reached.ts";
import { drawControl, drawMenu, drawTogether } from "./page.tsx";
import type { Refusal, SessionControls } from "./payloads.ts";
import { keepPlace } from "./place.ts";
import { requestRedraw } from "./redraw.ts";
import { str } from "./rules/notification-rules.ts";
import { pauseOf } from "./rules/paused-and-silenced.ts";
import { whyNotPausable } from "./rules/pausing-words.ts";
import { sendForReply, sessionPath, startingName } from "./server.ts";
import {
  controlLive,
  currentSession,
  displayedTitle,
  endStage,
  sessionOf,
  silenceShown,
  startingOver,
  tagShown,
} from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as EndingStore from "./stores/ending.ts";
import { drop, put } from "./stores/keyed.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as ControlsStore from "./stores/session-controls.ts";
import * as TerminalStore from "./stores/terminal.ts";

/* How long a question about a session, or about all of them, stands without an answer. */
export const CONFIRM_MS = 5000;
/* Longer than the board server's grace period and forced stage together. */
const STARTING_END_MS = 20000;

const COULD_NOT_END = "Could not end this session: ";

/* The session whose End session control the page offers: the one on screen, in whatever view, while
   it is live or has a pause left to give up. */
function endControlSession(): ListedSession | null {
  const session = shownSession();
  if (!session || startingOver(session.id)) return null;
  return controlLive() || hasPauseAlone(session) ? session : null;
}

function shownSession(): ListedSession | undefined {
  return BoardStore.phase.value !== "loading" ? currentSession() : undefined;
}

/* Whether nothing of the session runs and its pause still stands. */
function hasPauseAlone(session: ListedSession): boolean {
  return !session.live && !session.resuming && !!pauseOf(session);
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
  if (!hostReached()) return;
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
  if (!hostReached()) return;
  const starting = startingName(sid) !== null;
  const session = sessionOf(sid);
  const failure =
    session && hasPauseAlone(session)
      ? "Could not give up the pause: "
      : COULD_NOT_END;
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
      setEndError(sid, failure + (error || "HTTP " + reply.status));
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
    setEndError(sid, COULD_NOT_END + "it is still running");
    requestRedraw();
  }, STARTING_END_MS);
}

/* A session that is over gets no reason: it would show once the session is resumed. One whose pause
   could not be given up is not over yet. */
function setEndError(sid: string, reason: string): void {
  const session = sessionOf(sid);
  if (session?.live || (session && pauseOf(session)))
    put(EndingStore.endErrors, sid, { reason, live: !!session.live });
}

function forgetEndError(sid: string): void {
  if (EndingStore.endErrors.value[sid]) drop(EndingStore.endErrors, sid);
}

function endReason(session: ListedSession): string {
  const error = EndingStore.endErrors.value[session.id];
  if (error) return error.reason;
  return session.ending?.state === "failed"
    ? COULD_NOT_END + str(session.ending.reason)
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
  if (pauseControlHasFocus()) return focusPauseControl;
  if (sessionIdControlHasFocus()) return focusSessionIdControl;
  return () => {};
}

function readMenu(end: EndSnapshot | null): MenuSnapshot | null {
  const session = shownSession();
  if (!session) return null;
  const live = controlLive();
  /* A starting session has only an id of the page's own. */
  const sessionId = session.starting ? null : session.id;
  return {
    sid: session.id,
    title: displayedTitle(session),
    usable: live || !!sessionId,
    live,
    end,
    archive: readArchive(session),
    tag: readTag(session),
    pause: readPause(session),
    attach: live ? readAttach(session) : null,
    sessionId,
  };
}

/* The server names a session that a terminal can join. */
function readAttach(session: ListedSession): AttachSnapshot | null {
  const name = str(session.name);
  if (!session.live || !name) return null;
  const sid = session.id;
  const said = SelectionStore.windowSaid.value;
  return {
    sid,
    name,
    underWay: !!SelectionStore.windowsOpening.value[sid],
    said: said?.sid === sid ? said : null,
  };
}

/* Null where the server knows no session controls: it is asked for them, and pauses nothing. */
function readPause(session: ListedSession): PauseSnapshot | null {
  const controls = ControlsStore.controls.value;
  if (!controls || session.starting || session.unreadable) return null;
  const sid = session.id;
  const can = controls[sid];
  const entries = pauseEntries(session, can);
  const why =
    can && session.live && !pauseOf(session) ? whyNotPausable(can) : "";
  const outcome = ControlsStore.pressOutcomes.value[sid];
  const failed = outcome && !outcome.ok ? outcome.words : "";
  const silence = session.archived
    ? null
    : {
        silenced: silenceShown(session),
        failed: ControlsStore.silencesFailed.value[sid]?.words ?? "",
      };
  if (!entries.length && !why && !failed && !silence) return null;
  return {
    sid,
    entries,
    underWay: !!ControlsStore.pressesUnderWay.value[sid],
    why,
    failed,
    silence,
  };
}

function pauseEntries(
  session: ListedSession,
  can: SessionControls | undefined,
): PauseEntry[] {
  if (endStage(session) === "ending") return [];
  if (!session.live) {
    if (!can?.resumable || session.resuming) return [];
    const locations = can.locations ?? [];
    return locations.length > 1 || locations.includes("cage")
      ? ["resume", "resume-in"]
      : ["resume"];
  }
  const pause = pauseOf(session);
  if (!pause) return can?.pausable ? ["pause", "force"] : [];
  switch (pause.state) {
    case "pausing":
      return pause.forced ? ["resume"] : ["force", "resume"];
    case "paused":
      return ["resume"];
    case "resuming":
      return [];
  }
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
    pause: endedPause(session),
  };
}

function endedPause(session: ListedSession): EndSnapshot["pause"] {
  if (!pauseOf(session)) return "none";
  return session.live ? "with" : "only";
}
