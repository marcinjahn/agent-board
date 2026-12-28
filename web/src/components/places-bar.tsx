/* The bar at the lower edge of a phone's page, which leads to the places of the session on screen. */

import { createRef } from "preact";

import type { DrawingName } from "../drawings.ts";
import * as Marks from "../marks.ts";
import { openSession } from "../open-session.ts";
import type { Place } from "../rules/places.ts";
import type { PlacesOnScreen } from "../session-places.ts";
import { Icon, PlaceCount } from "./marks.tsx";

const PLACE_DRAWINGS: Record<Place, DrawingName> = {
  items: "items",
  initiative: "initiative",
  control: "terminal",
};

const bar = createRef<HTMLElement>();

export function PlacesBar({
  sid,
  places,
  current,
  waiting,
  onWheel,
}: PlacesOnScreen & { onWheel: (event: WheelEvent) => void }) {
  return (
    <nav
      ref={bar}
      class="places-bar"
      id="places-bar"
      aria-label={Marks.PLACES_LABEL}
      onWheel={onWheel}
    >
      {places.map((place) => (
        <button
          key={place}
          {...Marks.placeAttributes(place, current)}
          class="place-button"
          onClick={() => openSession(sid, place)}
        >
          <span class="place-drawing">
            <Icon name={PLACE_DRAWINGS[place]} />
            {place === "items" && <PlaceCount counted={waiting} />}
          </span>
          {Marks.PLACE_LABELS[place]}
        </button>
      ))}
    </nav>
  );
}

/* 0 while the bar is hidden or not on the page. */
export function placesBarHeight(): number {
  return bar.current?.offsetHeight ?? 0;
}

export function placesBarHasFocus(): boolean {
  return !!bar.current?.contains(document.activeElement);
}
