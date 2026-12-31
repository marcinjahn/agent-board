/* What floats over the lower end of a phone's page: the bar that leads to the places of the session
   on screen, and beside it the button for a message to the session. */

import { createRef } from "preact";

import { cssMilliseconds, cssValue } from "../css-values.ts";
import { frameBox } from "../frame.ts";
import * as Marks from "../marks.ts";
import { openSession } from "../open-session.ts";
import type { MessageTarget } from "../rules/message-button.ts";
import type { Place } from "../rules/places.ts";
import type { PlacesOnScreen } from "../session-places.ts";
import * as MessageStore from "../stores/messages.ts";
import { Icon, PlaceCount } from "./marks.tsx";
import { MessageButton } from "./message-button.tsx";

/* What stays free between the page's content and the bar, in CSS pixels. */
const GAP_ABOVE = 8;

const row = createRef<HTMLDivElement>();
const bar = createRef<HTMLElement>();
const highlight = createRef<HTMLSpanElement>();

function currentButton(): HTMLElement | null {
  return (
    bar.current?.querySelector<HTMLElement>('[aria-current="true"]') ?? null
  );
}

/* Has the ground of the current place slide from where it was to the button that now is current. */
function slideHighlight(from: number): void {
  const ground = highlight.current;
  const to = currentButton();
  if (!ground || !to || to.offsetLeft === from) return;
  if (!matchMedia("(prefers-reduced-motion: no-preference)").matches) return;
  for (const slide of ground.getAnimations()) slide.cancel();
  ground.style.left = `${to.offsetLeft}px`;
  ground.style.top = `${to.offsetTop}px`;
  ground.style.width = `${to.offsetWidth}px`;
  ground.style.height = `${to.offsetHeight}px`;
  ground.dataset.sliding = "";
  const slide = ground.animate(
    [
      { transform: `translateX(${from - to.offsetLeft}px)` },
      { transform: "none" },
    ],
    {
      duration: cssMilliseconds("--motion-move"),
      easing: cssValue("--motion-ease"),
    },
  );
  /* A slide that another one has cancelled leaves the ground to that one. */
  slide.finished.then(
    () => delete ground.dataset.sliding,
    () => {},
  );
}

function goTo(sid: string, place: Place): void {
  const from = currentButton()?.offsetLeft;
  openSession(sid, place);
  if (from !== undefined) slideHighlight(from);
}

/* The bar and the message button. The message box opens over the row, which then keeps its place
   unseen. */
export function PlacesRow({
  places,
  target,
  onWheel,
}: {
  places: PlacesOnScreen;
  target: MessageTarget;
  onWheel: (event: WheelEvent) => void;
}) {
  const boxOpen = MessageStore.openBox.value !== null;
  return (
    <div
      ref={row}
      class="places-row"
      id="places-row"
      data-message-open={boxOpen ? "" : undefined}
      onWheel={onWheel}
    >
      <PlacesBar {...places} inert={boxOpen} />
      <MessageButton sid={places.sid} target={target} isOpen={boxOpen} />
    </div>
  );
}

function PlacesBar({
  sid,
  places,
  current,
  waiting,
  inert,
}: PlacesOnScreen & { inert: boolean }) {
  return (
    <nav
      ref={bar}
      class="places-bar"
      id="places-bar"
      aria-label={Marks.PLACES_LABEL}
      inert={inert}
    >
      <span ref={highlight} class="place-highlight" aria-hidden="true" />
      {places.map((place) => (
        <button
          key={place}
          {...Marks.placeAttributes(place, current)}
          class="place-button"
          onClick={() => goTo(sid, place)}
        >
          <span class="place-drawing">
            <Icon name={Marks.PLACE_DRAWINGS[place]} />
            {place === "items" && <PlaceCount counted={waiting} />}
          </span>
          {Marks.PLACE_LABELS[place]}
        </button>
      ))}
    </nav>
  );
}

/* The room the row takes of the frame's lower end, which is --places-height of the style sheet. 0
   while the row is hidden or not on the page. */
export function placesBarRoom(): number {
  const element = bar.current;
  if (!element?.offsetHeight) return 0;
  return frameBox().bottom - element.getBoundingClientRect().top + GAP_ABOVE;
}

export function placesRowHasFocus(): boolean {
  return !!row.current?.contains(document.activeElement);
}
