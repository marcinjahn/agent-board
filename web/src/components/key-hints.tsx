/* The keyboard shortcuts of the page. */

import * as Marks from "../marks.ts";
import { keyOfPlace } from "../rules/places.ts";
import type { Place } from "../rules/places.ts";
import { KeyHint } from "./marks.tsx";

/* Which keys work beside those that always do. */
export type UsableShortcuts = {
  /** The search field is on screen. */
  search: boolean;
  /** Those of the session on screen. */
  places: Place[];
  /** The terminal stands beside the Overview. */
  besideTerminal: boolean;
  /** Side by side the session has a Control view, open or as its rail. */
  controlPane: boolean;
  /** Side by side a message box is in sight. */
  messageBox: boolean;
  /** A key shows this list. */
  list: boolean;
};

export function KeyHints({
  search,
  places,
  besideTerminal,
  controlPane,
  messageBox,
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
      <KeyHint keys={["enter"]} label="open" />
      <KeyHint
        keys={["space"]}
        label="mark an action as done, answer a decision, go to a dialog, show or hide the tasks of a phase"
      />
      <KeyHint keys={["esc"]} label="close what is open" />
      {besideTerminal && <KeyHint keys={["i"]} label="type in the terminal" />}
      {messageBox && <KeyHint keys={["m"]} label="write a message" />}
      <KeyHint keys={["n"]} label="start a session" />
      {list && <KeyHint keys={["["]} label="close or open the sessions" />}
      {controlPane && (
        <KeyHint keys={["]"]} label="close or open the Control view" />
      )}
      {list && <KeyHint keys={["?"]} label="keyboard shortcuts" />}
    </p>
  );
}
