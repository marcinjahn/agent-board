/* What a pause, a silence and a resumed start change of how a session is listed, counted and told
   of. The server has the same rule (`crates/board-core/src/paused_and_silenced.rs`); the cases in
   `web/tests/fixtures/paused-and-silenced.json` hold both to them. */

import type { Pause } from "../payloads.ts";
import { instant } from "./time-ago.ts";

/* What the rule reads of a session. A board file may hold anything there, and what cannot be read
   counts as absent. */
export type PausedAndSilencedFacts = {
  live?: unknown;
  pause?: unknown;
  silenced?: unknown;
  resuming?: unknown;
  resumeFailed?: unknown;
};

/* How a session stands without a pause. */
export type Ordinary = { group: string; count: number };

export type PausedAndSilenced = {
  /** The group in place of the ordinary one, or null. */
  group: "paused" | null;
  /** What to say in place of the session's state, or null. */
  words: string | null;
  count: number;
  /** Whether the count is part of a total. */
  inTotal: boolean;
  /** Whether the notice that a paused session works again is due. */
  noticeDue: boolean;
  backgroundRunning: number | null;
};

const PAUSE_STATES: readonly unknown[] = ["pausing", "paused", "resuming"];

function membersOf(value: unknown): Record<string, unknown> {
  return typeof value === "object" && value !== null ? { ...value } : {};
}

function isTime(value: unknown): value is string {
  return typeof value === "string" && instant(value) !== null;
}

/* The pause of the session or null. One of a session that is not live is not running, whatever it
   says itself. */
export function pauseOf(session: PausedAndSilencedFacts): Pause | null {
  const { state, forced, askedAt } = membersOf(session.pause);
  const isReadable =
    PAUSE_STATES.includes(state) &&
    typeof forced === "boolean" &&
    isTime(askedAt);
  if (!isReadable) return null;
  const pause = session.pause as Pause;
  return pause.notRunning || session.live
    ? pause
    : { ...pause, notRunning: true };
}

/* How the session stands as a pause and its liveness go. What became of a press holds for as long as
   this is the same. */
export function pauseStanding(session: PausedAndSilencedFacts): string {
  const pause = pauseOf(session);
  return JSON.stringify([
    !!session.live,
    pause && [
      pause.state,
      pause.forced,
      pause.askedAt,
      pause.resumeAskedAt,
      !!pause.notRunning,
    ],
  ]);
}

export function isSilenced(session: PausedAndSilencedFacts): boolean {
  return isTime(membersOf(session.silenced).since);
}

/* The words of the resumed start or null. The server gives them with it; the start alone is read as
   well. */
function resumedStartWords(session: PausedAndSilencedFacts): string | null {
  if (session.resuming) {
    const { words } = membersOf(session.resuming);
    return typeof words === "string" ? words : "Resuming…";
  }
  const { words, reason = session.resumeFailed } = membersOf(
    session.resumeFailed,
  );
  if (typeof reason !== "string") return null;
  return typeof words === "string" ? words : "Could not be resumed: " + reason;
}

export function pausedAndSilenced(
  session: PausedAndSilencedFacts,
  ordinary: Ordinary,
): PausedAndSilenced {
  const pause = pauseOf(session);
  const inTotal = !isSilenced(session);
  return {
    group:
      pause && (pause.notRunning || ordinary.group !== "waiting")
        ? "paused"
        : null,
    words: resumedStartWords(session) ?? pause?.words ?? null,
    count: pause?.notRunning ? 0 : ordinary.count,
    inTotal,
    noticeDue:
      inTotal && !pause?.notRunning && !!pause?.workingAgain?.noticeDue,
    backgroundRunning: pause?.backgroundRunning ?? null,
  };
}

/* Since when the words of the session hold, or undefined where that is not known: a resumed start
   has no time, and nothing tells when the Claude Code of a paused session stopped running. */
export function wordsSince(
  session: PausedAndSilencedFacts,
): string | undefined {
  const pause = pauseOf(session);
  if (!pause || pause.notRunning || resumedStartWords(session) !== null)
    return undefined;
  if (pause.state === "pausing") return pause.askedAt;
  if (pause.state === "resuming") return pause.resumeAskedAt;
  return pause.workingAgain?.since ?? pause.pausedAt;
}
