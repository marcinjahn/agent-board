/* The keyboard shortcuts of the page. */

import * as Marks from "../marks.ts";
import { keyOfPlace } from "../rules/places.ts";
import type { Place } from "../rules/places.ts";
import { KeyHint } from "./marks.tsx";

/* Which keys work beside those that always do. */
export type UsableShortcuts = {
  /** The search field is there or can come. */
  search: boolean;
  /** Those of the session on screen. */
  places: Place[];
  /** The terminal stands beside the Overview. */
  besideTerminal: boolean;
  /** Side by side the session has a Control view, open or as its rail. */
  controlPane: boolean;
  /** A key shows this list. */
  list: boolean;
};

export function KeyHints({
  search,
  places,
  besideTerminal,
  controlPane,
  list,
}: UsableShortcuts) {
  return (
    <p class="keys" id="key-list">
      {places.map((place) => (
        <KeyHint
          key={place}
          keys={[keyOfPlace(place)]}
          label={Marks.PLACE_LABELS[place]}
        />
      ))}
      {search && <KeyHint keys={["/"]} label="search" />}
      <KeyHint keys={["j", "k"]} label="move" />
      <KeyHint keys={["h", "l"]} label="switch session" />
      <KeyHint keys={["space"]} label="check or answer" />
      <KeyHint keys={["enter"]} label="open link" />
      {besideTerminal && <KeyHint keys={["i"]} label="type in the terminal" />}
      <KeyHint keys={["n"]} label="start a session" />
      {list && <KeyHint keys={["["]} label="close or open the sessions" />}
      {controlPane && (
        <KeyHint keys={["]"]} label="close or open the Control view" />
      )}
      {list && <KeyHint keys={["?"]} label="keyboard shortcuts" />}
    </p>
  );
}
