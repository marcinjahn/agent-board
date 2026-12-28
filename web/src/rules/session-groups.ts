/* The rule of how a session stands in the sessions list: in which group, with which mark, and what
   its second line says. */

import type { DrawingName } from "../drawings.ts";
import { waitingWords } from "../marks.ts";
import { stateWords } from "./session-state.ts";
import type { ShownState, StateName } from "./session-state.ts";

export type SessionGroup = "waiting" | "running" | "ended";

export type RowMark = {
  drawing: DrawingName;
  tone: "needs" | "accent" | "good" | "idle" | "faint";
};

export type SessionRow = {
  group: SessionGroup;
  mark: RowMark;
  /** The second line, without its time and without `stateAfter`. */
  words: string;
  /** The state that ends the second line of a row with a count, or empty. */
  stateAfter: string;
  /** The time whose age follows `words`, or empty. */
  time: string;
};

/* What decides over a row: the state as SessionState.shown() gives it, whether the session's board
   could not be read, and when the session was last updated. */
export type RowFacts = Pick<
  ShownState,
  "state" | "label" | "headerText" | "count" | "toRead" | "trouble" | "since"
> & { unreadable: boolean; updatedAt: string };

/* The groups in the order of the list. */
export const SESSION_GROUPS: readonly { name: SessionGroup; label: string }[] =
  [
    { name: "waiting", label: "Waiting for you" },
    { name: "running", label: "Running" },
    { name: "ended", label: "Ended" },
  ];

const WAITING: readonly StateName[] = ["waiting", "blocked", "error"];

/* The states that the words of a count leave to be said. Of the others, waiting is what the count
   says, ended is said by the group, and your turn and no state add nothing to what is counted. */
const SAID_BESIDE_COUNT: readonly StateName[] = [
  "blocked",
  "error",
  "working",
  "quiet",
  "starting",
  "ending",
  "finished",
];

/* The states that go on since the session was last heard of. */
const DATED_BY_UPDATE: readonly StateName[] = [
  "none",
  "finished",
  "your_turn",
  "ended",
];

function groupOf(facts: RowFacts): SessionGroup {
  if (facts.state === "ended") return "ended";
  return facts.unreadable ||
    facts.count > facts.toRead ||
    WAITING.includes(facts.state)
    ? "waiting"
    : "running";
}

function markOf(group: SessionGroup, state: StateName): RowMark {
  if (group === "waiting") return { drawing: "block", tone: "needs" };
  if (group === "ended") return { drawing: "small-ring", tone: "faint" };
  if (state === "finished") return { drawing: "check", tone: "good" };
  if (state === "your_turn" || state === "none")
    return { drawing: "small-ring", tone: "idle" };
  return { drawing: "disc", tone: "accent" };
}

function wordsOf(facts: RowFacts): Pick<SessionRow, "words" | "stateAfter"> {
  if (facts.trouble) return { words: facts.trouble.text, stateAfter: "" };
  const waiting = waitingWords(facts);
  if (!waiting) return { words: stateWords(facts), stateAfter: "" };
  return {
    words: waiting,
    stateAfter: SAID_BESIDE_COUNT.includes(facts.state)
      ? stateWords(facts)
      : "",
  };
}

export function sessionRow(facts: RowFacts): SessionRow {
  const group = groupOf(facts);
  return {
    group,
    mark: markOf(group, facts.state),
    ...wordsOf(facts),
    time:
      facts.since ||
      (DATED_BY_UPDATE.includes(facts.state) ? facts.updatedAt : ""),
  };
}
