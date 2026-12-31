/* Pausing, resuming and silencing a session. */

import { signal } from "@preact/signals";

import type { SessionControls } from "../payloads.ts";
import type { PauseTarget } from "../rules/pause-target.ts";
import { sessionTag } from "../rules/session-tag.ts";
import { PAUSE_TARGET_KEY, storedValue } from "./remembered.ts";

/* By sid, what the server last said can be done with a session. Null while it has not said it yet,
   and where it is from before it could, which `controlsAbsent` tells apart. */
export const controls = signal<Record<string, SessionControls> | null>(null);

/* The server said that it knows no session controls. */
export const controlsAbsent = signal<boolean>(false);

export type Press = "pause" | "resume" | "start";

/* By sid, the press of a session that is on its way. */
export const pressesUnderWay = signal<Record<string, Press>>({});

export type PressOutcome = {
  press: Press;
  ok: boolean;
  /** Why it was refused, or the warning of a start that was made. "" where nothing is to be said. */
  words: string;
  /** Which refusal it was, if the server named it. */
  kind?: string;
  /** How the session stood when this was noted, from pauseStanding(). */
  standing: string;
};

/* By sid, what became of the last press of a session. */
export const pressOutcomes = signal<Record<string, PressOutcome>>({});

export type SilenceFailure = {
  words: string;
  /** How the session stood, from pauseStanding(), and whether the board had it silenced. Null until
      the board is read after the failure. */
  noted: { standing: string; silenced: boolean } | null;
};

/* By sid, why a session was not silenced, or not taken out of silence. */
export const silencesFailed = signal<Record<string, SilenceFailure>>({});

export const pausingAll = signal<boolean>(false);

/* The report of the last Pause all, a sentence each, or null before the first. */
export const pauseAllReport = signal<string[] | null>(null);

/* Pause all asks to be confirmed. */
export const pauseAllConfirm = signal<boolean>(false);

/* The timer that takes that question back. */
export const pauseAllConfirmTimer = signal<number>(0);

/* What Pause all is pressed for, as this browser last chose it. A word that is no session tag reads
   as all sessions. */
export const pauseTarget = signal<PauseTarget>(
  sessionTag(storedValue(PAUSE_TARGET_KEY)),
);

/* The list to choose it from is open. */
export const pauseTargetsOpen = signal<boolean>(false);

/* The sid of the session whose sheet to resume it is open. */
export const resumeSheet = signal<string | null>(null);
