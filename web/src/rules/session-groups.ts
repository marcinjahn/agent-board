/* The rule of how a session stands in the sessions list: in which group, with which mark, and what
   its second line says. */

import { waitingWords } from "../marks.ts";
import type { InitiativeSummary } from "../payloads.ts";
import type { LinePart } from "./line-parts.ts";
import {
  isSilenced,
  pausedAndSilenced,
  pauseOf,
  wordsSince,
} from "./paused-and-silenced.ts";
import type {
  PausedAndSilenced,
  PausedAndSilencedFacts,
} from "./paused-and-silenced.ts";
import { backgroundWords } from "./pausing-words.ts";
import { markBesideCount, sessionMark } from "./row-marks.ts";
import type { RowMark } from "./row-marks.ts";
import { waitsForUser } from "./session-state.ts";
import type { ShownState, StateName } from "./session-state.ts";
import { rowStateParts, rowStateText } from "./state-parts.ts";

export type SessionGroup = "waiting" | "running" | "paused" | "ended";

export type SessionRow = {
  group: SessionGroup;
  /** The mark at the start of the row in the list. */
  mark: RowMark;
  /** The mark of the session in the rail, which has no count beside it. */
  railMark: RowMark;
  /** The second line: what waits, the state with its time, and how far the initiative is. */
  parts: LinePart[];
  /** What waits and the state, for where no time is kept up to date. */
  words: string[];
  /** The session has a pause, in whatever group it stands. */
  paused?: true;
  silenced?: true;
};

/* What decides over a row: the state as SessionState.shown() gives it, whether the session's board
   could not be read, the summary of its initiative, and the session itself for its pause, its
   silence and its resumed start. */
export type RowFacts = Pick<
  ShownState,
  | "state"
  | "label"
  | "headerText"
  | "count"
  | "toRead"
  | "trouble"
  | "since"
  | "heard"
> & {
  unreadable: boolean;
  initiative?: InitiativeSummary;
  session?: PausedAndSilencedFacts;
};

/* The groups in the order of the list. */
export const SESSION_GROUPS: readonly { name: SessionGroup; label: string }[] =
  [
    { name: "waiting", label: "Waiting for you" },
    { name: "running", label: "Running" },
    { name: "paused", label: "Paused" },
    { name: "ended", label: "Ended" },
  ];

/* The states that the words of a count leave to be said. Of the others, ended is said by the
   group, and your turn and no state add nothing to a count with something that needs the user. */
const SAID_BESIDE_COUNT: readonly StateName[] = [
  "blocked",
  "error",
  "working",
  "quiet",
  "starting",
  "ending",
  "finished",
  "waiting",
];

/* Reports ask nothing of the user, so a row that counts only them says these states as well. */
const SAID_BESIDE_REPORTS: readonly StateName[] = ["your_turn", "none"];

function groupOf(facts: RowFacts): SessionGroup {
  if (facts.state === "ended") return "ended";
  return facts.unreadable ||
    facts.count > facts.toRead ||
    waitsForUser(facts.state)
    ? "waiting"
    : "running";
}

function saysState(facts: RowFacts): boolean {
  return (
    facts.count === 0 ||
    SAID_BESIDE_COUNT.includes(facts.state) ||
    (facts.count === facts.toRead && SAID_BESIDE_REPORTS.includes(facts.state))
  );
}

/* How far the initiative is. What of it waits for the user is left out beside a count of the
   session's own, which leads the line already. */
function progressParts(
  { total, counts, groups, problem }: InitiativeSummary,
  count: number,
): LinePart[] {
  if (problem || !(total > 0)) return [];
  const completed = (groups ? groups.completed : counts.completed) || 0;
  const said = [`${completed} of ${total} ${total === 1 ? "phase" : "phases"}`];
  if (groups && groups.waiting > 0 && count === 0)
    said.push(
      `${groups.waiting} ${groups.waiting === 1 ? "waits" : "wait"} for you`,
    );
  if (groups && groups.work > 0) said.push(`${groups.work} in work`);
  return said.map((text) => ({ text }));
}

type Line = Pick<SessionRow, "parts" | "words">;

/* What the row says of the state. The words of a pause or a resumed start stand in its place, but a
   row that waits for the user by its state alone still says that state first, and one that stopped
   on an error says so whatever else waits. */
function stateLine(facts: RowFacts, control: PausedAndSilenced): Line {
  const state: Line = saysState(facts)
    ? {
        parts: rowStateParts(facts, !!facts.initiative),
        words: [rowStateText(facts)],
      }
    : { parts: [], words: [] };
  if (control.words === null) return state;
  const waitsByState =
    control.group === null &&
    waitsForUser(facts.state) &&
    (facts.count === facts.toRead || facts.state === "error");
  const since = wordsSince(facts.session ?? {});
  const background = control.backgroundRunning
    ? [backgroundWords(control.backgroundRunning)]
    : [];
  return {
    parts: [
      ...(waitsByState ? state.parts : []),
      { text: control.words, ...(since !== undefined && { since }) },
      ...background.map((text) => ({ text })),
    ],
    words: [...(waitsByState ? state.words : []), control.words, ...background],
  };
}

function lineOf(facts: RowFacts, control: PausedAndSilenced): Line {
  if (facts.trouble) {
    const { text } = facts.trouble;
    return { parts: [{ text }], words: [text] };
  }
  const { initiative } = facts;
  const waiting = waitingWords(facts);
  const leading = waiting ? [waiting] : [];
  const state = stateLine(facts, control);
  return {
    parts: [
      ...leading.map((text) => ({ text })),
      ...state.parts,
      ...(initiative ? progressParts(initiative, facts.count) : []),
    ],
    words: [...leading, ...state.words],
  };
}

export function sessionRow(facts: RowFacts): SessionRow {
  const session = facts.session ?? {};
  const ordinary = groupOf(facts);
  const control = pausedAndSilenced(session, {
    group: ordinary,
    count: facts.count,
  });
  const group = control.group ?? ordinary;
  const silenced = isSilenced(session);
  const railMark = sessionMark(group, facts.state, silenced);
  const countSaysItWaits = group === "waiting" && facts.count > facts.toRead;
  return {
    group,
    mark: countSaysItWaits ? markBesideCount(facts.state) : railMark,
    railMark,
    ...lineOf(facts, control),
    ...(pauseOf(session) && { paused: true as const }),
    ...(silenced && { silenced }),
  };
}
