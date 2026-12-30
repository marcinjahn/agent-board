/* The line that says what becomes of the images. */

import { createRef } from "preact";

import { clearFinishedStatus } from "../images.ts";
import { sendTextAlone } from "../message-box.ts";
import { hostHeld } from "./host-held.ts";
import { keepFocus } from "./keep-focus.ts";
import { Icon } from "./marks.tsx";

const line = createRef<HTMLDivElement>();
const text = createRef<HTMLSpanElement>();

/* The line's greatest height is written by `images.ts`, which measures it; no render does. */
export function statusElements(): { line: HTMLElement; text: HTMLElement } {
  if (!line.current || !text.current)
    throw new Error("the image status is not on the page");
  return { line: line.current, text: text.current };
}

export type StatusSnapshot = {
  /** "" for nothing to say. */
  sentence: string;
  /** It is about work that still goes on, so it cannot be closed. */
  underWay: boolean;
  offersTextAlone: boolean;
};

export function ImageStatus({
  sentence,
  underWay,
  offersTextAlone,
  scrolls,
}: StatusSnapshot & { scrolls: boolean }) {
  const shown = sentence ? " shown" : "";
  return (
    <div
      class={"image-status" + shown + (scrolls ? " scrolls" : "")}
      id="image-status"
      role="status"
      ref={line}
    >
      <span class="mark ok" hidden={!underWay}>
        <Icon name="disc" />
      </span>
      <span
        class="image-status-text"
        tabIndex={scrolls ? 0 : undefined}
        ref={text}
        onPointerDown={keepFocus}
      >
        {sentence}
      </span>
      <button
        type="button"
        class="btn quiet image-status-alone"
        hidden={!offersTextAlone}
        onPointerDown={keepFocus}
        onClick={sendTextAlone}
        {...hostHeld()}
      >
        Send the text alone
      </button>
      <button
        type="button"
        class="btn quiet image-status-close"
        aria-label="Close"
        hidden={!sentence || underWay}
        onPointerDown={keepFocus}
        onClick={clearFinishedStatus}
      >
        <Icon name="close" />
      </button>
    </div>
  );
}
