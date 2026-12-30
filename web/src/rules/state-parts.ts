/* The rule of which time belongs to a session's state, and of the parts that say the state with it
   in the session's row, in its header and in the bar of a phone. */

import type { LinePart } from "./line-parts.ts";
import { stateWords } from "./session-state.ts";
import type { ShownState, StateName } from "./session-state.ts";
import { instant } from "./time-ago.ts";

type TimedState = Pick<
  ShownState,
  "state" | "label" | "headerText" | "since" | "heard"
>;

/* `lasts`: for how long the state goes on. `silent`: for how long nothing was heard. `finished` and
   `stopped`: how long ago that happened. `last active`: when the session was last heard of. These
   three are the words of a part of its own, so that the time never makes the state's words longer
   and always says what it is of. */
type Timing =
  "lasts" | "silent" | "finished" | "stopped" | "last active" | "none";

const TIMINGS: Record<StateName, Timing> = {
  working: "lasts",
  quiet: "silent",
  blocked: "lasts",
  waiting: "lasts",
  finished: "finished",
  error: "stopped",
  your_turn: "lasts",
  none: "last active",
  ended: "last active",
  starting: "none",
  ending: "none",
};

/* The states that a row, which has less room, says in fewer words. */
const ROW_TEXTS: Partial<Record<StateName, string>> = {
  working: "Working",
  quiet: "No word",
  waiting: "waiting",
};

function timed(text: string, state: TimedState): LinePart[] {
  const timing = TIMINGS[state.state];
  if (timing === "lasts") return [{ text, since: state.since }];
  if (timing === "silent") return [{ text, since: state.heard }];
  if (timing === "none") return [{ text }];
  const at = timing === "last active" ? state.heard : state.since;
  return instant(at) === null ? [{ text }] : [{ text }, { text: timing, at }];
}

export function rowStateText(state: TimedState): string {
  return ROW_TEXTS[state.state] ?? stateWords(state);
}

/* Beside an initiative the row does not say for how long Claude works: how far the initiative is
   tells more, and needs the room. */
export function rowStateParts(
  state: TimedState,
  hasInitiative: boolean,
): LinePart[] {
  const text = rowStateText(state);
  return state.state === "working" && hasInitiative
    ? [{ text }]
    : timed(text, state);
}

export function headerParts(state: TimedState): LinePart[] {
  /* "Waiting for you for 4 min" would be hard to read as one part. */
  return state.state === "waiting"
    ? [{ text: state.headerText }, ...timed("", state)]
    : timed(state.headerText, state);
}

/* The parts without the times that run on, for a state read from the kept board: how long it has lasted
   is not known there. A time of day is one of the words, and stays. */
export function partsWithoutRunningTimes(
  parts: readonly LinePart[],
): LinePart[] {
  return parts
    .filter(({ text, at }) => text && !at)
    .map(({ since: _, ...part }) => part);
}

/* The bar has no room for a time, except for the one without which its words say nothing. */
export function barPart(state: TimedState): LinePart {
  const text = stateWords(state);
  return state.state === "quiet" ? { text, since: state.heard } : { text };
}
