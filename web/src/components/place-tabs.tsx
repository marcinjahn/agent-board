/* The row of tabs at the lower edge of the header, which leads to the places of the session on
   screen. */

import { createRef } from "preact";
import type { TargetedKeyboardEvent } from "preact";
import { useEffect } from "preact/hooks";

import * as Marks from "../marks.ts";
import { openSession } from "../open-session.ts";
import { placeOfTabKey } from "../rules/places.ts";
import type { PlacesOnScreen } from "../session-places.ts";
import { Icon, PlaceCount } from "./marks.tsx";

const row = createRef<HTMLDivElement>();

export function PlaceTabs({
  sid,
  places,
  current,
  waiting,
  waitingPhases,
}: PlacesOnScreen) {
  /* However the place was chosen: only the chosen tab can be reached with the Tab key. Not in a layout
     effect: a redraw ends by giving the focus back to the element that had it before. */
  useEffect(focusChosenTab, [current]);

  const pressKey = (event: TargetedKeyboardEvent<HTMLElement>) => {
    const place = placeOfTabKey(places, current, event);
    if (!place) return;
    event.preventDefault();
    event.stopPropagation();
    openSession(sid, place);
  };

  return (
    <div
      ref={row}
      class="place-tabs"
      role="tablist"
      aria-label={Marks.PLACES_LABEL}
      onKeyDown={pressKey}
    >
      {places.map((place) => {
        const phases = place === "initiative" ? waitingPhases : 0;
        return (
          <button
            key={place}
            {...Marks.placeTabAttributes(place, current, phases)}
            class="place-tab"
            onClick={() => openSession(sid, place)}
          >
            <span class="place-tab-words">
              <Icon name={Marks.PLACE_DRAWINGS[place]} />
              {Marks.PLACE_LABELS[place]}
              {place === "items" && <PlaceCount counted={waiting} />}
              {phases > 0 && (
                <span
                  {...Marks.waitingPhasesAttributes(phases, waiting.silenced)}
                />
              )}
            </span>
          </button>
        );
      })}
    </div>
  );
}

/* Takes the focus from another tab of the row to the chosen one, and from nowhere else. */
function focusChosenTab(): void {
  const focused = document.activeElement;
  if (!focused || !row.current?.contains(focused)) return;
  const chosen = row.current.querySelector<HTMLElement>(
    '[aria-selected="true"]',
  );
  if (chosen !== focused) chosen?.focus({ preventScroll: true });
}
