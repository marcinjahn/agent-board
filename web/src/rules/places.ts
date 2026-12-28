/* The places of a session: which it has, and at which one the reader lands. */

import type { View } from "./page-layout.ts";

export type Place = "items" | "initiative" | "control";

export type PlaceFacts = {
  /** Started from the board and not registered yet. */
  starting: boolean;
  hasInitiative: boolean;
  /** Its terminal can be shown: it has not ended and is controllable. */
  hasTerminal: boolean;
};

export type Landing = {
  place: Place;
  /** The place asked for is not there, so an address that names it is to be corrected. */
  corrected: boolean;
};

const KEYS: Partial<Record<string, Place>> = {
  "1": "items",
  "2": "initiative",
  "3": "control",
};

/* In the order they are shown in. */
export function placesOf(facts: PlaceFacts): Place[] {
  if (facts.starting) return ["control"];
  const places: Place[] = ["items"];
  if (facts.hasInitiative) places.push("initiative");
  if (facts.hasTerminal) places.push("control");
  return places;
}

/* Also the view to remember for a session left at `place`, so the initiative is never remembered. */
export function viewOf(place: Place): View {
  return place === "control" ? "control" : "overview";
}

/* Where a session entered from the sessions list opens, whatever is remembered for it. */
export function placeOnEntering({
  starting,
}: Pick<PlaceFacts, "starting">): Place {
  return starting ? "control" : "items";
}

/* Where the reader lands who asked for no place: after a change of the arrangement or a switch of
   the open session beside the list. */
export function placeRemembered(view: View, facts: PlaceFacts): Place {
  return landingAt(view === "control" ? "control" : "items", facts).place;
}

/* Where an address that names `place` leads, and what becomes of the open place when the session
   changes. */
export function landingAt(place: Place, facts: PlaceFacts): Landing {
  return placesOf(facts).includes(place)
    ? { place, corrected: false }
    : { place: placeOnEntering(facts), corrected: true };
}

/* Null for a key that means no place, or one the session lacks. */
export function placeOfKey(key: string, facts: PlaceFacts): Place | null {
  const place = Object.hasOwn(KEYS, key) ? KEYS[key] : undefined;
  return place && placesOf(facts).includes(place) ? place : null;
}
