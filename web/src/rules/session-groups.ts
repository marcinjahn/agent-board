/* The rule of how a session stands in the sessions list: in which group, with which mark, and what
   its second line says. */

import { waitingWords } from "../marks.ts";
import type { InitiativeSummary } from "../payloads.ts";
import type { LinePart } from "./line-parts.ts";
import { sessionMark } from "./row-marks.ts";
import type { RowMark } from "./row-marks.ts";
import type { ShownState, StateName } from "./session-state.ts";
import { rowStateParts, rowStateText } from "./state-parts.ts";

export type SessionGroup = "waiting" | "running" | "ended";

export type SessionRow = {
  group: SessionGroup;
  mark: RowMark;
  /** The second line: what waits, the state with its time, and how far the initiative is. */
  parts: LinePart[];
  /** What waits and the state, for where no time is kept up to date. */
  words: string[];
};

/* What decides over a row: the state as SessionState.shown() gives it, whether the session's board
   could not be read, and the summary of its initiative. */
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
> & { unreadable: boolean; initiative?: InitiativeSummary };

/* The groups in the order of the list. */
export const SESSION_GROUPS: readonly { name: SessionGroup; label: string }[] =
  [
    { name: "waiting", label: "Waiting for you" },
    { name: "running", label: "Running" },
    { name: "ended", label: "Ended" },
  ];

const WAITING: readonly StateName[] = ["waiting", "blocked", "error"];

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
    WAITING.includes(facts.state)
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

function lineOf(facts: RowFacts): Pick<SessionRow, "parts" | "words"> {
  if (facts.trouble) {
    const { text } = facts.trouble;
    return { parts: [{ text }], words: [text] };
  }
  const { initiative } = facts;
  const waiting = waitingWords(facts);
  const leading = waiting ? [waiting] : [];
  const said = saysState(facts);
  return {
    parts: [
      ...leading.map((text) => ({ text })),
      ...(said ? rowStateParts(facts, !!initiative) : []),
      ...(initiative ? progressParts(initiative, facts.count) : []),
    ],
    words: [...leading, ...(said ? [rowStateText(facts)] : [])],
  };
}

export function sessionRow(facts: RowFacts): SessionRow {
  const group = groupOf(facts);
  return {
    group,
    mark: sessionMark(group, facts.state),
    ...lineOf(facts),
  };
}
