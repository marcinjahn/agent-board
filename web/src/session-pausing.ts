/* What the user asks of a session: to pause, to go on, to be started again and to be silenced. */

import { refresh } from "./board-reading.ts";
import { hostReached } from "./host-reached.ts";
import { showNeedsYouCount } from "./needs-you.ts";
import { tellHistory } from "./page-history.ts";
import { makeRoomForSheet } from "./page.tsx";
import type {
  CageMode,
  PauseAllReply,
  Refusal,
  ResumedStartReply,
  SessionLocation,
} from "./payloads.ts";
import { keepPlace } from "./place.ts";
import { redraw, requestRedraw } from "./redraw.ts";
import { str } from "./rules/notification-rules.ts";
import {
  isSilenced,
  pauseOf,
  pauseStanding,
} from "./rules/paused-and-silenced.ts";
import type { PauseTarget } from "./rules/pause-target.ts";
import * as PausingWords from "./rules/pausing-words.ts";
import type { RefusedPress } from "./rules/pausing-words.ts";
import { sendForReply, sessionPath } from "./server.ts";
import type { Reply } from "./server.ts";
import { readSessionControlsAnew } from "./session-controls.ts";
import {
  endStage,
  needsYouCount,
  sessionOf,
  silenceShown,
  tagShown,
} from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import { drop, put } from "./stores/keyed.ts";
import * as RowStore from "./stores/rows.ts";
import * as ControlsStore from "./stores/session-controls.ts";
import type { Press, SilenceFailure } from "./stores/session-controls.ts";

/* Where to start a session again, with what permissions in a cage, and whether in a terminal
   window where the server's setting is not to decide. */
export type StartChoice = {
  location: SessionLocation;
  mode?: CageMode;
  window?: boolean;
};

/* ---------- one session ---------- */

export function pauseSession(sid: string, force: boolean): Promise<void> {
  return press(sid, "pause", "/pause", { force }, PausingWords.pressRefused);
}

export function resumeSession(sid: string): Promise<void> {
  if (!sessionOf(sid)?.live) return startAgain(sid);
  return press(sid, "resume", "/resume", {}, PausingWords.pressRefused);
}

/* Without a `choice` it starts where it ran. */
export function startAgain(sid: string, choice?: StartChoice): Promise<void> {
  const directory = ControlsStore.controls.value?.[sid]?.directory;
  return press(sid, "start", "/resumed-start", choice ?? {}, (refused) =>
    PausingWords.resumedStartRefused(refused, directory),
  );
}

/* Sends what the user pressed. The page draws no state of its own making: it says that the press is
   on its way until the board that has it is read. */
async function press(
  sid: string,
  pressed: Press,
  path: string,
  body: object,
  wordsOf: (refused: RefusedPress) => string,
): Promise<void> {
  if (!hostReached()) return;
  if (!sessionOf(sid) || ControlsStore.pressesUnderWay.value[sid]) return;
  drop(ControlsStore.pressOutcomes, sid);
  put(ControlsStore.pressesUnderWay, sid, pressed);
  redraw();
  const reply = await sendForReply(sessionPath(sid) + path, body).catch(
    () => null,
  );
  /* A read that fails is for the poll to report. */
  await refresh().catch(() => {});
  drop(ControlsStore.pressesUnderWay, sid);
  const session = sessionOf(sid);
  const outcome = outcomeOf(reply, wordsOf);
  /* Noted after the read, as the change it brings may be what the refusal is about. */
  if (session)
    put(ControlsStore.pressOutcomes, sid, {
      press: pressed,
      standing: pauseStanding(session),
      ...outcome,
    });
  if (outcome.ok) drop(ControlsStore.silencesFailed, sid);
  requestRedraw();
  readSessionControlsAnew();
}

function outcomeOf(
  reply: Reply | null,
  wordsOf: (refused: RefusedPress) => string,
): { ok: boolean; words: string; kind?: string } {
  if (reply?.ok) {
    const { warning } = (reply.body ?? {}) as Partial<ResumedStartReply>;
    return { ok: true, words: str(warning) };
  }
  const { kind, error } = (reply?.body ?? {}) as Partial<Refusal>;
  const words = wordsOf({ status: reply?.status ?? 0, kind, error });
  return { ok: false, words, ...(kind && { kind }) };
}

/* ---------- silence ---------- */

/* Shows it at once, then writes it. While a write for the session is under way the change only waits
   for it, so that the last one chosen is the last one written. */
export function setSilenced(sid: string, silenced: boolean): void {
  const session = sessionOf(sid);
  if (!session || !hostReached()) return;
  const failedBefore = !!ControlsStore.silencesFailed.value[sid];
  drop(ControlsStore.silencesFailed, sid);
  if (silenced === silenceShown(session)) {
    if (failedBefore) redraw();
    return;
  }
  const underWay = RowStore.pendingSilences.value[sid]?.answeredAt === null;
  put(RowStore.pendingSilences, sid, {
    silenced,
    at: new Date().toISOString(),
    answeredAt: null,
  });
  redraw();
  countAnew();
  if (!underWay) void writeSilence(sid);
}

async function writeSilence(sid: string): Promise<void> {
  const chosen = RowStore.pendingSilences.value[sid];
  if (!chosen) return;
  const { silenced } = chosen;
  const saved = await sendForReply(sessionPath(sid) + "/silenced", {
    silenced,
  }).then(
    ({ ok }) => ok,
    () => false,
  );
  const last = RowStore.pendingSilences.value[sid] ?? chosen;
  if (last !== chosen && !(saved && last.silenced === silenced))
    return writeSilence(sid);
  const failure = saved
    ? null
    : { words: PausingWords.silenceNotSaved(), noted: null };
  if (!failure)
    put(RowStore.pendingSilences, sid, {
      ...last,
      answeredAt: BoardStore.reads.value,
    });
  else
    keepPlace(() => {
      drop(RowStore.pendingSilences, sid);
      put(ControlsStore.silencesFailed, sid, failure);
      requestRedraw();
      countAnew();
    });
  /* After a failure as well: a change written just before it is not on the page yet. */
  await refresh().catch(() => {});
  if (failure) noteStanding(sid, failure);
  readSessionControlsAnew();
}

/* A later press may have taken the failure away or put its own in the place of this one. */
function noteStanding(sid: string, failure: SilenceFailure): void {
  const session = sessionOf(sid);
  if (!session || ControlsStore.silencesFailed.value[sid] !== failure) return;
  put(ControlsStore.silencesFailed, sid, {
    ...failure,
    noted: {
      standing: pauseStanding(session),
      silenced: isSilenced(session),
    },
  });
}

/* Offline the title counts nothing. */
function countAnew(): void {
  if (hostReached()) showNeedsYouCount(needsYouCount());
}

/* ---------- all sessions ---------- */

/* The sessions that Pause all would ask for `target`, by what the page knows. The server has the
   last word. */
export function sessionsAtWork(target: PauseTarget): ListedSession[] {
  const all: ListedSession[] = BoardStore.sessions.value;
  return all.filter(
    (session) =>
      (target === null || tagShown(session) === target) &&
      !!session.live &&
      !!ControlsStore.controls.value?.[session.id]?.pausable &&
      !pauseOf(session) &&
      endStage(session) !== "ending" &&
      isAtWork(session),
  );
}

function isAtWork({ derivedState }: ListedSession): boolean {
  const { state } = (derivedState ?? {}) as { state?: unknown };
  return state === "working" || state === "blocked";
}

export async function pauseAll(
  force: boolean,
  target: PauseTarget,
): Promise<void> {
  if (ControlsStore.pausingAll.value || !hostReached()) return;
  ControlsStore.pauseAllReport.value = null;
  ControlsStore.pausingAll.value = true;
  redraw();
  const body = target === null ? { force } : { force, tag: target };
  const reply = await sendForReply("pauses", body).catch(() => null);
  await refresh().catch(() => {});
  ControlsStore.pausingAll.value = false;
  ControlsStore.pauseAllReport.value = reply?.ok
    ? PausingWords.pauseAllReport(reply.body as PauseAllReply, target)
    : [PausingWords.pauseAllRefused()];
  requestRedraw();
  readSessionControlsAnew();
}

/* ---------- the sheet to resume a session ---------- */

export function openResumeSheet(sid: string): void {
  if (!hostReached()) return;
  makeRoomForSheet();
  /* The sheet says only what became of the presses made in it. */
  drop(ControlsStore.pressOutcomes, sid);
  ControlsStore.resumeSheet.value = sid;
}

export function closeResumeSheet(): void {
  if (ControlsStore.resumeSheet.value === null) return;
  ControlsStore.resumeSheet.value = null;
  tellHistory({ what: "closed", over: "sheet" });
}

/* A start that was made closes the sheet. */
export async function resumeFromSheet(
  sid: string,
  choice?: StartChoice,
): Promise<void> {
  await startAgain(sid, choice);
  if (
    ControlsStore.resumeSheet.value === sid &&
    ControlsStore.pressOutcomes.value[sid]?.ok
  )
    closeResumeSheet();
}
