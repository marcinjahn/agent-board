/* The switch between the places of the session on screen, which stands in the header. */

import * as Marks from "../marks.ts";
import { openSession } from "../open-session.ts";
import type { PlacesOnScreen } from "../session-places.ts";
import { PlaceCount } from "./marks.tsx";

export function PlaceSwitch({ sid, places, current, waiting }: PlacesOnScreen) {
  return (
    <div class="places" role="group" aria-label={Marks.PLACES_LABEL}>
      {places.map((place) => (
        <button
          key={place}
          {...Marks.placeAttributes(place, current)}
          class="btn place"
          onClick={() => openSession(sid, place)}
        >
          {Marks.PLACE_LABELS[place]}
          {place === "items" && <PlaceCount counted={waiting} />}
        </button>
      ))}
    </div>
  );
}
