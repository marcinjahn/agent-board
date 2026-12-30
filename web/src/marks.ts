/* The classes and words of the counts, the trouble signs, the places and the notices. An attribute
   that is undefined is left out. */

import type { DrawingName } from "./drawings.ts";
import type { Place } from "./rules/places.ts";
import type {
  ShownState,
  Trouble,
  WaitingCount,
} from "./rules/session-state.ts";

export type SignTone = Trouble["tone"];

const NEEDS_YOU = "Needs you";
const TO_READ = "To read";
/* Between the parts of a line of words. */
export const SEPARATOR = " · ";

/* What a count is drawn from; the state is left out where the count is not of a whole session. */
export type Counted = WaitingCount &
  Partial<Pick<ShownState, "state" | "label">> & {
    /** Of a session that does not call for the user. */
    silenced?: true;
  };

function waitingLabel({ state, label }: Counted): string {
  return state === "waiting" && label ? label : "";
}

/* The number of the reports that wait to be read; "" for none. */
export function toReadWords(count: number): string {
  return count > 0 ? count + " to read" : "";
}

/* What kind of thing waits, or the state itself where it is that, and how many of them are reports
   where not all are. */
function countTitle(counted: Counted): string {
  const { count, toRead } = counted;
  const mixed = count > toRead;
  const lead = waitingLabel(counted) || (mixed ? NEEDS_YOU : TO_READ);
  return mixed && toRead > 0 ? lead + SEPARATOR + toReadWords(toRead) : lead;
}

/* How much needs the user and how much is to read, each only where there is any; "" for none. */
export function waitingWords({ count, toRead }: WaitingCount): string {
  const needing = count - toRead;
  return [
    needing > 0 ? needing + (needing === 1 ? " needs you" : " need you") : "",
    toReadWords(toRead),
  ]
    .filter((words) => words !== "")
    .join(", ");
}

function countLabel(counted: Counted): string {
  const { count, toRead } = counted;
  const mixed = toRead > 0 && toRead < count;
  return (mixed ? count + " in all: " : "") + waitingWords(counted);
}

/* Reports ask nothing of the user, so a count of them alone does not have the colour of what
   waits. Nor does any count of a silenced session. */
function countClass({ count, toRead, silenced }: Counted): string {
  return count > 0 && (silenced || count === toRead) ? "count quiet" : "count";
}

/* The count of what waits for the user. `alone` says that no words beside it say the state, so its
   label has to where the state is that the session waits. */
export function countAttributes(counted: Counted, alone?: boolean) {
  const state = alone ? waitingLabel(counted) : "";
  const label = countLabel(counted);
  return {
    class: countClass(counted) + " count-mark",
    role: "img" as const,
    title: countTitle(counted),
    "aria-label": state ? state + ", " + label : label,
  };
}

export const PLACE_LABELS: Record<Place, string> = {
  items: "Overview",
  initiative: "Initiative",
  control: "Control",
};

export const PLACE_DRAWINGS: Record<Place, DrawingName> = {
  items: "items",
  initiative: "initiative",
  control: "terminal",
};

/* The ids of the blocks that hold the places. */
const PLACE_BLOCKS: Record<Place, string> = {
  items: "main-items",
  initiative: "main-initiative",
  control: "control",
};

/* What names the buttons that lead to the places of the session on screen. */
export const PLACES_LABEL = "Places of the session";

function placeButtonId(place: Place): string {
  return "place-" + place;
}

/* A button of the floating bar that leads to a place. */
export function placeAttributes(place: Place, current: Place) {
  return {
    type: "button" as const,
    id: placeButtonId(place),
    "aria-current": place === current ? ("true" as const) : undefined,
  };
}

/* A tab that leads to a place. The Tab key stops at the chosen one alone. */
export function placeTabAttributes(
  place: Place,
  current: Place,
  waitingPhases: number,
) {
  const chosen = place === current;
  return {
    type: "button" as const,
    id: placeButtonId(place),
    role: "tab" as const,
    "aria-selected": chosen,
    "aria-controls": PLACE_BLOCKS[place],
    tabIndex: chosen ? undefined : -1,
    title: waitingPhasesWords(waitingPhases) || undefined,
  };
}

/* The block of a place that a tab leads to. */
export function placePanelAttributes(place: Place) {
  return {
    role: "tabpanel" as const,
    "aria-labelledby": placeButtonId(place),
  };
}

/* "" for none. */
export function waitingPhasesWords(count: number): string {
  if (count <= 0) return "";
  return (
    count + (count === 1 ? " phase waits for you" : " phases wait for you")
  );
}

/* The mark on a tab whose place has phases that wait for the user. */
export function waitingPhasesAttributes(count: number, silenced?: boolean) {
  return {
    class: silenced ? "place-mark quiet" : "place-mark",
    role: "img" as const,
    "aria-label": waitingPhasesWords(count),
  };
}

/* The count on a button or a tab that leads to a place. */
export function placeCountAttributes(counted: Counted) {
  return {
    class: countClass(counted),
    title: countTitle(counted),
    "aria-label": countLabel(counted),
  };
}

export function troubleDrawing(tone: SignTone): DrawingName {
  return `trouble-${tone}`;
}

/* A trouble sign beside words that say the trouble, so for the eye alone. */
export function signAttributes(tone: SignTone) {
  return { class: "trouble " + tone, "aria-hidden": "true" as const };
}

export function noticeClass(tone: SignTone): string {
  return tone === "bad" ? "note bad" : "note";
}
