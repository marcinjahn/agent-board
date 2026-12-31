/* The mark at the start of a row in a grouped list, for everything that is such a row: which drawing
   it is and in which tone. Amber (`needs`) is only for what waits for the user. */

import type { DrawingName } from "../drawings.ts";
import type { MarkKind } from "./initiative-section.ts";
import type { SessionGroup } from "./session-groups.ts";
import { waitsForUser } from "./session-state.ts";
import type { StateName } from "./session-state.ts";

export type RowMark = {
  drawing: DrawingName;
  tone: "needs" | "accent" | "good" | "warn" | "bad" | "idle" | "faint";
  /** The drawing stands on a square of its own. */
  square?: boolean;
  /** Claude works at this very time in the session that the mark is of. */
  working?: true;
};

/* `needs`: the user has to do something about it. */
export type ItemState = "needs" | "open" | "done" | "dropped";

const DONE: RowMark = { drawing: "check", tone: "good" };
const WAITS_FOR_USER: RowMark = { drawing: "block", tone: "needs" };
const PAUSED: RowMark = { drawing: "pause", tone: "idle" };
const QUIET: RowMark = { drawing: "small-ring", tone: "idle" };

/* The board may send a kind that this page does not know. */
const KINDS: Partial<Record<string, DrawingName>> = {
  decision: "question",
  action: "check",
  report: "report",
  pr: "pull-request",
  dialog: "terminal",
  waiting: "clock",
};

/* The mark that says of a session as a whole that something of it waits, open items included. A
   silenced session does not call for the user, so nothing of its mark is amber. */
export function sessionMark(
  group: SessionGroup,
  state: StateName,
  silenced = false,
): RowMark {
  const mark = groupMark(group, state);
  return silenced && mark.tone === "needs" ? { ...mark, tone: "idle" } : mark;
}

function groupMark(group: SessionGroup, state: StateName): RowMark {
  if (group === "waiting") return WAITS_FOR_USER;
  return group === "paused" ? PAUSED : stateMark(state);
}

/* For a row whose count already says that something needs the user: what the session does, and
   nothing amber, also where the state is itself a wait. */
export function markBesideCount(state: StateName): RowMark {
  return waitsForUser(state) ? QUIET : stateMark(state);
}

/* The mark of the state alone, for where it stands beside the words of the state. */
export function stateMark(state: StateName): RowMark {
  if (waitsForUser(state)) return WAITS_FOR_USER;
  if (state === "ended") return { drawing: "small-ring", tone: "faint" };
  if (state === "finished") return DONE;
  if (state === "your_turn" || state === "none") return QUIET;
  return {
    drawing: "disc",
    tone: "accent",
    ...(state === "working" && { working: true }),
  };
}

/* `kind` is the item's own, or "dialog" for one that is open in the session's terminal. */
export function itemMark(kind: string, state: ItemState): RowMark {
  if (state === "done") return DONE;
  if (state === "dropped") return { drawing: "small-ring", tone: "faint" };
  return {
    drawing: KINDS[kind] ?? "minus",
    tone: state === "needs" ? "needs" : "idle",
    square: true,
  };
}

/* A phase or a task that waits may wait for another one or for a check as well as for the user. */
export function stepMark(kind: MarkKind, waitsForUser: boolean): RowMark {
  if (waitsForUser) return WAITS_FOR_USER;
  if (kind === "done") return DONE;
  if (kind === "running") return { drawing: "disc", tone: "accent" };
  if (kind === "warn") return { drawing: "trouble-warn", tone: "warn" };
  return { drawing: "small-ring", tone: "idle" };
}
