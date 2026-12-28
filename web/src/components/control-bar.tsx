/* The bar over the terminal: how it is doing, whose the keyboard is, and the End session control.
   Under the phone's bar the same element is the session menu, see `control-bar.ts`, which also
   writes whether it is open; no render does. */

import { createRef } from "preact";

import { closeControlView } from "../layout.ts";
import * as Marks from "../marks.ts";
import type { ControlMark } from "../control-view.ts";
import { EndControl } from "./end-control.tsx";
import type { EndSnapshot } from "./end-control.tsx";
import { Icon, KeyHint } from "./marks.tsx";
import { focusRailButton } from "./terminal-rail.tsx";

const bar = createRef<HTMLDivElement>();
const close = createRef<HTMLButtonElement>();

export function controlBar(): HTMLElement {
  if (!bar.current) throw new Error("the Control bar is not on the page");
  return bar.current;
}

/* Gives the focus to the button that closes the terminal beside the Overview. */
export function focusTerminalClose(): void {
  close.current?.focus({ preventScroll: true });
}

function closeTerminalBeside(): void {
  closeControlView(true);
  focusRailButton();
}

export type ControlBarProps = {
  /** `mark` is null until the bar first says something. */
  state: { text: string; mark: ControlMark | null };
  /** Whether the next chord leaves the terminal or reaches it; null without a hint. */
  keys: "leave" | "reach" | null;
  end: EndSnapshot | null;
  /** The terminal stands beside the Overview. */
  beside: boolean;
};

export function ControlBar({ state, keys, end, beside }: ControlBarProps) {
  const { text, mark } = state;
  return (
    <div class="control-bar" id="control-bar" ref={bar}>
      <span class="control-said">
        <span
          id="control-mark"
          class={mark ? Marks.markClass(mark) : undefined}
          aria-hidden="true"
        >
          {mark && <Icon key={mark.shape} name={mark.shape} />}
        </span>
        <span class="control-state" id="control-state" role="status">
          {text}
        </span>
      </span>
      <span class="control-keys" id="control-keys" hidden={!keys}>
        {keys === "leave" && (
          <KeyHint keys={["Alt", "`"]} label="back to Overview" />
        )}
        {keys === "reach" && (
          <KeyHint keys={["i"]} label="or click to type here" />
        )}
      </span>
      <EndControl end={end} />
      <button
        type="button"
        class="btn"
        id="terminal-close"
        aria-label="Close the terminal"
        title="Close the terminal"
        hidden={!beside}
        ref={close}
        onClick={closeTerminalBeside}
      >
        <Icon name="terminal-close" />
        Close
      </button>
    </div>
  );
}
