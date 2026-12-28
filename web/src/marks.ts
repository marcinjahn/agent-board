/* The classes and words of the state marks, the counts and the notices. An attribute that is
   undefined is left out. */

import type { DrawingName } from "./drawings.ts";
import type { Place } from "./rules/places.ts";
import type {
  ShownState,
  Trouble,
  WaitingCount,
} from "./rules/session-state.ts";

export type SignTone = Trouble["tone"];

export function markClass(shown: { shape: string; tone: string }): string {
  return "mark mark-" + shown.shape + " " + shown.tone;
}

/* The mark of a state, as SessionState.shown() gives it. `worded` says that words beside it say
   the state, so a screen reader is not to hear the mark as well. */
export function markAttributes(
  shown: Pick<ShownState, "shape" | "tone" | "label">,
  worded?: boolean,
) {
  return {
    class: markClass(shown),
    role: worded ? undefined : ("img" as const),
    title: shown.label,
    "aria-label": worded ? undefined : shown.label,
    "aria-hidden": worded ? ("true" as const) : undefined,
  };
}

const NEEDS_YOU = "Needs you";
const TO_READ = "To read";
/* Between the parts of a line of words. */
export const SEPARATOR = " · ";

/* What a count is drawn from; the state is left out where the count is not of a whole session. */
export type Counted = WaitingCount &
  Partial<Pick<ShownState, "state" | "label">>;

function waitingLabel({ state, label }: Counted): string {
  return state === "waiting" && label ? label : "";
}

/* The number of the reports that wait to be read; "" for none. */
export function toReadWords(count: number): string {
  return count > 0 ? count + " to read" : "";
}

/* What stands beside a count: `lead` says what kind of thing waits, or the state itself where it is
   that, and `toRead` how many of them are reports, "" where `lead` says all. */
export function countWords(counted: Counted): { lead: string; toRead: string } {
  const { count, toRead } = counted;
  const mixed = count > toRead;
  return {
    lead: waitingLabel(counted) || (mixed ? NEEDS_YOU : TO_READ),
    toRead: mixed ? toReadWords(toRead) : "",
  };
}

/* The reports among a count, as they follow other words; "" for none. */
export function toReadAfter(toRead: string): string {
  return toRead && SEPARATOR + toRead;
}

/* The widest words that keep the place of the band beside a state, without and with the reports. */
export const WIDEST_BAND_WORDS = {
  narrow: NEEDS_YOU,
  wide: NEEDS_YOU + toReadAfter("00 to read"),
};

function countTitle(counted: Counted): string {
  const { lead, toRead } = countWords(counted);
  return lead + toReadAfter(toRead);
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

/* The count of what waits for the user. `alone` says that no words beside it say the state, so its
   label has to where the state is that the session waits. */
export function countAttributes(counted: Counted, alone?: boolean) {
  const state = alone ? waitingLabel(counted) : "";
  const label = countLabel(counted);
  return {
    class: "count count-mark",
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
    class: "count",
    title: countTitle(counted),
    "aria-label": countLabel(counted),
  };
}

export function troubleDrawing(tone: SignTone): DrawingName {
  return `trouble-${tone}`;
}

export function troubleAttributes(trouble: Trouble) {
  return {
    class: "trouble " + trouble.tone,
    role: "img" as const,
    title: trouble.text,
    "aria-label": trouble.text,
  };
}

/* A trouble sign beside words that say the trouble, so for the eye alone. */
export function signAttributes(tone: SignTone) {
  return { class: "trouble " + tone, "aria-hidden": "true" as const };
}

export function noticeClass(tone: SignTone): string {
  return tone === "bad" ? "note bad" : "note";
}
