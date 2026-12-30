/* The foot of the Overview: the message box of the session on screen, or the line in its place, with
   what became of the messages sent. It stands over the lower end of what scrolls. */

import { createRef } from "preact";
import { useLayoutEffect } from "preact/hooks";

import { frameBox } from "../frame.ts";
import { fitMessageField } from "../message-field.ts";
import type { GrowingBounds } from "../message-field.ts";
import type { OverviewMessage } from "../overview-message.ts";
import { undeliveredTo } from "../sent-messages.ts";
import { DeliveryBox } from "./delivery-box.tsx";
import type { MessageBoxElements } from "./message-box.tsx";
import { OpenControl } from "./sent-messages.tsx";

/* What the field may take of the frame, which an on-screen keyboard makes low. */
const FIELD_SHARE = 1 / 3;

const foot = createRef<HTMLDivElement>();
const box = createRef<MessageBoxElements>();

export function OverviewFoot({
  message,
  onResize,
  onWheel,
}: {
  message: OverviewMessage;
  onResize: () => void;
  onWheel: (event: WheelEvent) => void;
}) {
  const { form, session } = message;
  const shown = form !== "none" || undeliveredTo(session.id).length > 0;
  useLayoutEffect(() => {
    if (!foot.current) {
      /* An observer does not tell that its element has gone. */
      onResize();
      return;
    }
    const observer = new ResizeObserver(onResize);
    /* The room of the bar of the places is part of its padding. */
    observer.observe(foot.current, { box: "border-box" });
    return () => observer.disconnect();
  }, [onResize, shown]);
  if (!shown) return null;
  return (
    <div
      ref={foot}
      class="overview-foot"
      onWheel={(event) => {
        if (!scrollsItself(event.target)) onWheel(event);
      }}
    >
      {message.form === "line" && (
        <p class="overview-foot-line hint">
          {message.text}{" "}
          {message.leadsToControl && <OpenControl sid={session.id} />}
        </p>
      )}
      <DeliveryBox session={session} bounds={fieldBounds} elements={box} />
    </div>
  );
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

/* 0 while it is hidden or not on the page. The foot reaches down to the frame's edge, behind the bar
   of the places on a phone, so the room of that bar is part of its height. */
export function overviewFootHeight(): number {
  return foot.current?.getBoundingClientRect().height ?? 0;
}

/* What the foot takes of the frame's lower end: all of its height. */
export function overviewFootRoom(): number {
  return overviewFootHeight();
}
