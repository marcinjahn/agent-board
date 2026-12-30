/* The rule by which the page follows a session to its new sid: Claude Code gives a session a new sid
   after /clear or a resume, and the board reports the old sid's successor in `moved`. Also what
   happens to the terminal when the page replaces it, and where what the user does in a row on screen
   goes, which never follows a session, and how long a press there holds a redraw back. */

import type { Session } from "../payloads.ts";
import type { Place } from "./places.ts";

type Named = { id: string };

export type FollowInput = {
  sid: string;
  place: Place;
  sessions: (Pick<Session, "id" | "live"> &
    Partial<Pick<Session, "controllable">>)[];
  moved: unknown;
  terminalShown: boolean;
  connectionOpen: boolean;
  endedByConnection: boolean;
  heldPolls: number;
};

export type FollowDecision =
  | { action: "stay" }
  | { action: "hold" }
  | { action: "follow"; sid: string; place: Place };

export type SwitchInput = {
  state: string | null;
  from: string | null;
  shown: string | null;
  focusInTerminal: boolean;
};

export type TakeOver = {
  keepSize: boolean;
  focus: boolean;
  keepMessage: boolean;
};

export type PlaceInput<One> = {
  sid: string;
  itemId: string;
  sessions: Named[];
  itemsBy: Record<string, One[]>;
};

export type ItemPlace<One> = {
  item: One | null;
  missing: "session" | "item" | null;
};

export type HadFocus = {
  id: string | null;
  row: string | null;
  item: string | null;
};

export type FocusTarget = { item: string | null; disabled: boolean };

/* An event that is not of the mouse, as `blur`, has no buttons. */
export type PressEvent = {
  type: string;
  button?: number;
  buttons?: number;
  onControl: boolean;
};

/* The most steps of `moved` that are followed. */
var MAX_STEPS = 10;

/* The most polls in a row the page holds while a session is between its two hooks. */
var WAIT_POLLS = 2;

function own(object: object, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(object, key);
}

function find<One extends Named>(sessions: One[], sid: string): One | null {
  for (var i = 0; i < sessions.length; i++) {
    if (sessions[i].id === sid) return sessions[i];
  }
  return null;
}

function mapping(moved: unknown): Record<string, unknown> {
  return moved && typeof moved === "object"
    ? (moved as Record<string, unknown>)
    : {};
}

/* The last sid reached by following `moved` from `sid` that is in `sessions`, or null if the first
   step leads nowhere. A sid in `sessions` is followed whatever its state, so a session that has
   ended is reached as well. The walk stops at a sid it has already seen, at one that is not in
   `sessions`, and after MAX_STEPS steps. */
function target(sid: string, sessions: Named[], moved: unknown): string | null {
  var steps = mapping(moved);
  var seen = [sid];
  var current = sid;
  var last: string | null = null;
  for (var i = 0; i < MAX_STEPS; i++) {
    if (!own(steps, current)) break;
    var next = steps[current];
    if (typeof next !== "string" || seen.indexOf(next) !== -1) break;
    if (!find(sessions, next)) break;
    seen.push(next);
    last = next;
    current = next;
  }
  return last;
}

/* What the page does with the session `sid` it shows, on one board poll: follow it to its new sid
   (keeping `place`), hold (keep the terminal and do not act on this poll), or stay with the usual
   handling. Claude Code runs the SessionEnd hook for the old sid first, so the old sid shows as
   not live while still controllable; only the SessionStart hook of the new sid then moves the link.
   `hold` covers the moment between the two hooks.
   `terminalShown`: the terminal of `sid` was on screen before this poll, or the address names the
   place Control of `sid`. `connectionOpen`: the terminal connection for `sid` is open.
   `endedByConnection`: the server said over that connection that the session ended. `heldPolls`:
   how many polls in a row have already been held for `sid`. */
function decide(input: FollowInput): FollowDecision {
  var wanted = find(input.sessions, input.sid);
  var next = target(input.sid, input.sessions, input.moved);
  if (!wanted) {
    return next === null
      ? { action: "stay" }
      : { action: "follow", sid: next, place: input.place };
  }
  if (!wanted.live && !wanted.controllable && next !== null) {
    return input.terminalShown
      ? { action: "follow", sid: next, place: input.place }
      : { action: "stay" };
  }
  if (
    !wanted.live &&
    input.terminalShown &&
    input.connectionOpen &&
    !input.endedByConnection &&
    input.heldPolls < WAIT_POLLS
  ) {
    return { action: "hold" };
  }
  return { action: "stay" };
}

/* What the terminal that replaces the one on screen takes over from it. `state` is the control
   state of the session now shown, `from` the sid the page has just followed it from (null if it
   followed none), `shown` the sid whose terminal is on screen, and `focusInTerminal` whether that
   terminal has the focus. `keepSize`: the same session host is behind both, so the size is not
   given back in between. `focus`: the focus goes into the new terminal; it is never taken from
   anywhere else. `keepMessage`: the message box keeps its pending images, since it is still the same
   session; otherwise it gives them up, so that they never reach another one. */
function terminalSwitch(input: SwitchInput): TakeOver {
  var followed =
    input.state === "live" && input.from !== null && input.from === input.shown;
  return {
    keepSize: followed,
    focus: followed && input.focusInTerminal,
    keepMessage: followed,
  };
}

/* The key of an item among those of every session: an item's id is unique only in its session. */
function itemKey(sid: string, itemId: string): string {
  return sid + "/" + itemId;
}

/* The `item` of a row as the board has it now, given the `sid` and `itemId` the row was drawn from,
   or null. `missing` says what the board no longer has, "session" or "item", or is null; with
   either missing nothing may be written. `moved` has no say: a move takes only the link to the new
   sid, never the items, so an item of the same id there is another one. */
function itemPlace<One extends Named>(input: PlaceInput<One>): ItemPlace<One> {
  if (!find(input.sessions, input.sid))
    return { item: null, missing: "session" };
  var items = own(input.itemsBy, input.sid) ? input.itemsBy[input.sid] : [];
  var item = find(items, input.itemId);
  return { item: item, missing: item ? null : "item" };
}

/* The id of the element that gets the focus back after a redraw, or null. `had` is what had it: its
   `id`, and the `row` id and the itemKey() (`item`) of the row it was in, both null outside of
   one. `at` gives the element an id has now as `{ item, disabled }`, or null. The ids hold no sid,
   so after another session is drawn they may name an item of that one. */
function focusAfter(
  had: HadFocus,
  at: (id: string) => FocusTarget | null,
): string | null {
  var ids = [had.id, had.row].filter(function (id) {
    var now = id ? at(id) : null;
    return !!now && !now.disabled && now.item === had.item;
  });
  return ids.length ? ids[0] : null;
}

/* The rows that may get the focus once the row `key` is left, the best one first: itself, those that
   stood below it in `rows`, then those above it from the nearest on. */
function rowsAround(key: string, rows: string[]): string[] {
  var at = rows.indexOf(key);
  if (at < 0) return [key].concat(rows);
  return rows.slice(at).concat(rows.slice(0, at).reverse());
}

/* Whether the main mouse button is, after `event`, still pressed on the control its press began on.
   A redraw waits for that: it could take the control off the page before the release, and the click
   would be lost. `event` has the `type`, `button` and `buttons` of the browser's event, and whether
   it is `onControl`. A press can end without a release the page is told of: the browser makes a drag
   of it (`pointercancel`), the window loses the focus (`blur`), or the mouse comes back with the
   button up. A touch holds nothing: its mouse events come at once, with the click. */
function pressed(before: boolean, event: PressEvent): boolean {
  switch (event.type) {
    case "mousedown":
      return event.button === 0 ? event.onControl : before;
    case "mouseup":
      return before && event.button !== 0;
    case "mousemove":
      return before && ((event.buttons ?? 0) & 1) === 1;
    default:
      return false;
  }
}

export {
  MAX_STEPS,
  WAIT_POLLS,
  target,
  decide,
  terminalSwitch,
  itemKey,
  itemPlace,
  focusAfter,
  rowsAround,
  pressed,
};
