/* The foot of the Overview: the message box of the session on screen, or the line in its place, with
   what became of the messages sent. It stands over the lower end of what scrolls. On a phone it is
   a box that the message button opens in the row of the places. While it is closed it stays on the
   page unseen, so that a screen reader still tells what becomes of the messages. */

import { createRef } from "preact";
import { useLayoutEffect } from "preact/hooks";

import { frameBox } from "../frame.ts";
import { fitMessageField } from "../message-field.ts";
import type { GrowingBounds } from "../message-field.ts";
import { closeMessageBox } from "../message-opening.ts";
import type { OverviewMessage } from "../overview-message.ts";
import { NAME } from "../rules/message-button.ts";
import { undeliveredTo } from "../sent-messages.ts";
import * as LayoutStore from "../stores/layout.ts";
import * as MessageStore from "../stores/messages.ts";
import { DeliveryBox } from "./delivery-box.tsx";
import { keepFocus } from "./keep-focus.ts";
import { Icon } from "./marks.tsx";
import { messageButtonCentre } from "./message-button.tsx";
import type { MessageBoxElements } from "./message-box.tsx";
import { OpenControl } from "./sent-messages.tsx";

/* What the field may take of the frame, which an on-screen keyboard makes low. */
const FIELD_SHARE = 1 / 3;

const foot = createRef<HTMLDivElement>();
const box = createRef<MessageBoxElements>();
const closeButton = createRef<HTMLButtonElement>();

/* The id of the box that opens on a phone. */
export const OVERVIEW_FOOT_ID = "message-foot";

export function OverviewFoot({
  message,
  floats,
  onResize,
  onWheel,
}: {
  message: OverviewMessage;
  /** On a phone it stands in the row of the places once the user opens it there. */
  floats: boolean;
  onResize: () => void;
  onWheel: (event: WheelEvent) => void;
}) {
  const { form, session } = message;
  const shown = form !== "none" || undeliveredTo(session.id).length > 0;
  const isOpen = MessageStore.openBox.value !== null;
  const isClosed = floats && !isOpen;
  useLayoutEffect(() => {
    if (!foot.current) {
      /* An observer does not tell that its element has gone. */
      onResize();
      return;
    }
    const observer = new ResizeObserver(onResize);
    /* Its padding tells it from the frame's edge as well. */
    observer.observe(foot.current, { box: "border-box" });
    return () => observer.disconnect();
  }, [onResize, shown, isClosed]);
  useLayoutEffect(() => {
    if (floats) writeRevealOrigin();
    if (!shown) MessageStore.openBox.value = null;
  }, [floats, isOpen, shown]);
  if (!shown) return null;
  return (
    <div
      ref={foot}
      class="overview-foot"
      {...(floats && {
        id: OVERVIEW_FOOT_ID,
        role: "group",
        "aria-label": NAME,
        "data-floating": isOpen ? "open" : "closed",
        "data-form": form,
      })}
      onWheel={(event) => {
        if (!scrollsItself(event.target)) onWheel(event);
      }}
    >
      {floats && (
        <button
          ref={closeButton}
          type="button"
          class="btn quiet icon-only message-close"
          aria-label="Close the message box"
          title="Close the message box"
          inert={isClosed}
          onPointerDown={keepFocus}
          onClick={() => closeMessageBox("button")}
        >
          <Icon name="chevron-down" />
        </button>
      )}
      {message.form === "line" && (
        <p class="overview-foot-line hint" inert={isClosed}>
          {message.text}{" "}
          {message.leadsToControl && <OpenControl sid={session.id} />}
        </p>
      )}
      <DeliveryBox
        session={session}
        bounds={fieldBounds}
        elements={box}
        placeholder={floats ? "Message" : undefined}
        isClosed={isClosed}
      />
    </div>
  );
}

/* The box grows out of the message button and goes back into it. While the row does not stand on
   the page, the last centre stays. */
function writeRevealOrigin(): void {
  const centre = messageButtonCentre();
  const element = foot.current;
  if (!centre || !element) return;
  const frame = frameBox();
  /* Not by its box in the window, which is smaller while it is closed. */
  const x = centre.x - frame.left - element.offsetLeft;
  const y = centre.y - frame.top - element.offsetTop;
  element.style.setProperty("--reveal-x", `${x}px`);
  element.style.setProperty("--reveal-y", `${y}px`);
}

function fieldBounds(): GrowingBounds {
  return {
    grows: "focus",
    limit: (wanted) => Math.min(wanted, frameBox().height * FIELD_SHARE),
  };
}

/* The field or the list of sent messages, once it holds more than it shows. */
function scrollsItself(target: EventTarget | null): boolean {
  let element = target instanceof Element ? target : null;
  for (; element && element !== foot.current; element = element.parentElement)
    if (
      element.scrollHeight > element.clientHeight &&
      getComputedStyle(element).overflowY === "auto"
    )
      return true;
  return false;
}

/* Null while no message box stands in the Overview. */
export function overviewMessageBox(): MessageBoxElements | null {
  return box.current;
}

/* Fits the focused field to a frame that has another height. */
export function refitOverviewField(): void {
  if (box.current && box.current.field === document.activeElement)
    fitMessageField(box.current, fieldBounds());
}

export function overviewFoot(): HTMLElement | null {
  return foot.current;
}

/* Into the field, or to the first control of a box without one. */
export function focusOpenedBox(): void {
  (box.current?.field ?? closeButton.current)?.focus({ preventScroll: true });
}

type Stand = "foot" | "keyboard" | "row" | "closed";

/* Where the foot stands: at the frame's lower edge, on the on-screen keyboard, or over the row of
   the places. */
function stand(): Stand {
  if (LayoutStore.arrangement.value !== "phone") return "foot";
  if (!MessageStore.openBox.value) return "closed";
  return LayoutStore.keyboardUse.value === "page" ? "keyboard" : "row";
}

/* The height that the list has to leave free at its end: 0 while the foot is not on the page, and
   for a box over the row of the places, whose room the list has already. */
export function overviewFootHeight(): number {
  if (!foot.current || ["closed", "row"].includes(stand())) return 0;
  return foot.current.getBoundingClientRect().height;
}

/* What the foot covers of the frame's lower end. */
export function overviewFootRoom(): number {
  if (!foot.current || stand() !== "row") return overviewFootHeight();
  /* Not by its box in the window, which is smaller while it opens. */
  return frameBox().height - foot.current.offsetTop;
}
