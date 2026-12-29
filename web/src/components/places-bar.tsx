/* The bar that floats over the lower end of a phone's page and leads to the places of the session on
   screen. */

import { createRef } from "preact";

import type { DrawingName } from "../drawings.ts";
import { frameBox } from "../frame.ts";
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

/* What stays free between the page's content and the bar, in CSS pixels. */
const GAP_ABOVE = 8;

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

/* The room the bar takes of the frame's lower end, which is --places-height of the style sheet. 0
   while the bar is hidden or not on the page. */
export function placesBarRoom(): number {
  const element = bar.current;
  if (!element?.offsetHeight) return 0;
  return frameBox().bottom - element.getBoundingClientRect().top + GAP_ABOVE;
}

export function placesBarHasFocus(): boolean {
  return !!bar.current?.contains(document.activeElement);
}
