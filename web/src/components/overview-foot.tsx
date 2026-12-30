/* The foot of the Overview: the message box of the session on screen, or the line in its place. It
   stands over the lower end of what scrolls. */

import { createRef } from "preact";
import { useLayoutEffect } from "preact/hooks";

import { frameBox } from "../frame.ts";
import { fitMessageField } from "../message-field.ts";
import type { GrowingBounds } from "../message-field.ts";
import type { OverviewMessage } from "../overview-message.ts";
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
  useLayoutEffect(() => {
    const observer = new ResizeObserver(onResize);
    if (foot.current) observer.observe(foot.current);
    return () => observer.disconnect();
  }, [onResize]);
  return (
    <div
      ref={foot}
      class="overview-foot"
      onWheel={(event) => {
        if (!scrollsItself(event.target)) onWheel(event);
      }}
    >
      {message.form === "box" ? (
        <DeliveryBox
          session={message.session}
          bounds={fieldBounds}
          elements={box}
        />
      ) : (
        <p class="overview-foot-line hint">
          {message.text}{" "}
          {message.leadsToControl && <OpenControl sid={message.sid} />}
        </p>
      )}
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

/* 0 while it is hidden or not on the page. */
export function overviewFootHeight(): number {
  return foot.current?.getBoundingClientRect().height ?? 0;
}

/* What the foot takes of the frame's lower end, with what stands below it. */
export function overviewFootRoom(): number {
  if (!overviewFootHeight()) return 0;
  return frameBox().bottom - foot.current!.getBoundingClientRect().top;
}
