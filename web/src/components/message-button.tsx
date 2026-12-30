/* The round button beside the bar of the places, which opens the message box in their row or leads
   to Control's. */

import { createRef } from "preact";

import { messageLook, pressMessageButton } from "../message-opening.ts";
import type {
  MessageButtonLook,
  MessageTarget,
} from "../rules/message-button.ts";
import { Icon } from "./marks.tsx";
import { CONTROL_BOX_ID } from "./message-box.tsx";
import { OVERVIEW_FOOT_ID } from "./overview-foot.tsx";

const button = createRef<HTMLButtonElement>();

/* The id of what a press leads to. */
function leadsTo(press: MessageButtonLook["press"]): string | undefined {
  if (press === "none") return undefined;
  return press === "open" ? OVERVIEW_FOOT_ID : CONTROL_BOX_ID;
}

export function MessageButton({
  sid,
  target,
  isOpen,
}: {
  sid: string;
  target: MessageTarget;
  /** The message box stands in the row's place. */
  isOpen: boolean;
}) {
  const { press, isDimmed, name, mark } = messageLook(sid, target);
  return (
    <button
      ref={button}
      type="button"
      class="message-button"
      id="message-button"
      aria-label={name}
      title={name}
      aria-expanded={target.where === "control" ? undefined : isOpen}
      aria-controls={leadsTo(press)}
      aria-disabled={press === "none" ? "true" : undefined}
      data-dimmed={isDimmed ? "" : undefined}
      inert={isOpen}
      onClick={() => pressMessageButton(sid, press)}
    >
      <Icon name="message" />
      {mark && (
        <span class="message-mark" data-mark={mark} aria-hidden="true">
          {mark !== "draft" && "!"}
        </span>
      )}
    </button>
  );
}

/* False while an on-screen keyboard hides the row, and off the phone. */
export function messageButtonStands(): boolean {
  return !!button.current?.offsetHeight;
}

export function focusMessageButton(): void {
  button.current?.focus({ preventScroll: true });
}

/* Its centre in the window, or null while it does not stand on the page. */
export function messageButtonCentre(): { x: number; y: number } | null {
  if (!button.current || !messageButtonStands()) return null;
  const { left, top, width, height } = button.current.getBoundingClientRect();
  return { x: left + width / 2, y: top + height / 2 };
}
