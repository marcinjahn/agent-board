/* How the session on screen stands, for the header and for the bar of a phone: the words of a pause or
   a resumed start in the place of its state, and whether it can be resumed from there. */

import type { LinePart } from "./rules/line-parts.ts";
import {
  pausedAndSilenced,
  pauseOf,
  wordsSince,
} from "./rules/paused-and-silenced.ts";
import { backgroundWords, whyNotResumable } from "./rules/pausing-words.ts";
import { sessionMark, stateMark } from "./rules/row-marks.ts";
import type { RowMark } from "./rules/row-marks.ts";
import { waitsForUser } from "./rules/session-state.ts";
import type { ShownState } from "./rules/session-state.ts";
import { barPart, headerParts } from "./rules/state-parts.ts";
import { clockText } from "./rules/time-ago.ts";
import type { ListedSession } from "./sessions.ts";
import * as ControlsStore from "./stores/session-controls.ts";

export type SessionStanding = {
  parts: LinePart[];
  /** The same in the few words that a bar has room for. */
  brief: LinePart;
  mark: RowMark;
  /** A pause or a resumed start is said in the place of the state. */
  controlled: boolean;
  resumable: boolean;
  /** The session is over and the server has yet to say whether it can be resumed, so the header
      holds the room of "Resume". */
  holdsResumeRoom: boolean;
  /** A press is on its way, so another would do nothing. */
  underWay: boolean;
  /** Why an ended session cannot be resumed, or "". */
  why: string;
  /** The id to resume the session by outside the board, or "". */
  idToCopy: string;
  /** What became of the last presses, where the board does not show it. */
  notes: string[];
};

const BRIEF_WORDS = {
  pausing: "Pausing…",
  paused: "Paused",
  resuming: "Resuming…",
};

export function sessionStanding(
  session: ListedSession,
  shown: ShownState,
): SessionStanding {
  const sid = session.id;
  const ordinary: SessionStanding = {
    parts: headerParts(shown),
    brief: barPart(shown),
    mark: stateMark(shown.state),
    controlled: false,
    resumable: false,
    holdsResumeRoom: false,
    underWay: false,
    why: "",
    idToCopy: "",
    notes: [],
  };
  if (session.starting || session.unreadable || shown.state === "ending")
    return ordinary;

  const { words, backgroundRunning } = pausedAndSilenced(session, {
    group: "",
    count: 0,
  });
  const can = ControlsStore.controls.value?.[sid];
  const over = !session.live && !session.resuming;
  const why = over && can ? whyNotResumable(can) : "";
  const standing = {
    ...ordinary,
    resumable: over ? !!can?.resumable : canGoOn(session),
    holdsResumeRoom:
      over &&
      ControlsStore.controls.value === null &&
      !ControlsStore.controlsAbsent.value,
    underWay: !!ControlsStore.pressesUnderWay.value[sid],
    why,
    idToCopy: why && can?.whyNotResumable === "no_record" ? sid : "",
    notes: notesOf(sid, words),
  };
  if (words === null) return standing;

  /* A dialog in the terminal of a paused session still waits for the user. */
  const waits = waitsForUser(shown.state);
  const pause = pauseOf(session);
  return {
    ...standing,
    controlled: true,
    parts: [
      ...(waits ? ordinary.parts : []),
      controlPart(session, words),
      ...(backgroundRunning
        ? [{ text: backgroundWords(backgroundRunning) }]
        : []),
    ],
    brief: waits ? ordinary.brief : (briefPart(session) ?? ordinary.brief),
    mark: pause && !waits ? sessionMark("paused", shown.state) : ordinary.mark,
  };
}

function canGoOn(session: ListedSession): boolean {
  const state = session.live ? pauseOf(session)?.state : undefined;
  return state === "pausing" || state === "paused";
}

/* A pause that holds is told by the time of day it began, anything else by how long it lasts. */
function controlPart(session: ListedSession, words: string): LinePart {
  const pause = pauseOf(session);
  const isHolding =
    pause?.state === "paused" &&
    !pause.workingAgain &&
    !session.resuming &&
    !session.resumeFailed;
  const clock =
    isHolding && pause.pausedAt ? clockText(pause.pausedAt, Date.now()) : "";
  if (clock) return { text: words.replace(/^Paused/, `Paused since ${clock}`) };
  const since = wordsSince(session);
  return { text: words, ...(since !== undefined && { since }) };
}

function briefPart(session: ListedSession): LinePart | null {
  if (session.resuming) return { text: BRIEF_WORDS.resuming };
  const pause = pauseOf(session);
  return pause && { text: BRIEF_WORDS[pause.state] };
}

/* A failed start that the board tells of itself is not said twice. */
function notesOf(sid: string, said: string | null): string[] {
  const outcome = ControlsStore.pressOutcomes.value[sid]?.words ?? "";
  const silence = ControlsStore.silencesFailed.value[sid]?.words ?? "";
  return [outcome === said ? "" : outcome, silence].filter(Boolean);
}
