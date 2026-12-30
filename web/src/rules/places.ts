/* The places of a session: which it has, and at which one the reader lands. */

import type { View } from "./page-layout.ts";

export type Place = "items" | "initiative" | "control";

/** The places that the Overview is parted into. */
export type OverviewPlace = Exclude<Place, "control">;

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

const KEYS: Record<Place, string> = {
  items: "1",
  initiative: "2",
  control: "3",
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

/* The initiative is never remembered, so the Overview by itself means the items. */
export function placeOfView(view: View): Place {
  return view === "control" ? "control" : "items";
}

/* What the Overview shows while the reader is at `place`: the items where that is the terminal. */
export function overviewPlace(place: Place): OverviewPlace {
  return place === "initiative" ? "initiative" : "items";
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
  return landingAt(placeOfView(view), facts).place;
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
  return placesOf(facts).find((place) => KEYS[place] === key) ?? null;
}

export function keyOfPlace(place: Place): string {
  return KEYS[place];
}

type PressedKey = Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "metaKey">;

/* The place that a key chooses while a tab of `places` has the focus, null for a key that the row of
   tabs leaves to the page or the browser. */
export function placeOfTabKey(
  places: Place[],
  chosen: Place,
  { key, ctrlKey, altKey, metaKey }: PressedKey,
): Place | null {
  if (ctrlKey || altKey || metaKey) return null;
  const at = places.indexOf(chosen);
  switch (key) {
    case "ArrowLeft":
      return places.at(at - 1) ?? null;
    case "ArrowRight":
      return places[(at + 1) % places.length] ?? null;
    case "Home":
      return places[0] ?? null;
    case "End":
      return places.at(-1) ?? null;
    default:
      return null;
  }
}
