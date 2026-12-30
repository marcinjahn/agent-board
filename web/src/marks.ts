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
  items: "Items",
  initiative: "Initiative",
  control: "Control",
};

/* What names the buttons that lead to the places of the session on screen. */
export const PLACES_LABEL = "Places of the session";

/* A button that leads to a place, wherever it stands. */
export function placeAttributes(place: Place, current: Place) {
  return {
    type: "button" as const,
    id: "place-" + place,
    "aria-current": place === current ? ("true" as const) : undefined,
  };
}

/* The count on such a button. */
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
