/* The bar over the terminal beside or without the Overview: how the terminal is doing and whose the
   keyboard is. Below the bar of a phone it is not shown. */

import { createRef } from "preact";

import { closeControlView } from "../layout.ts";
import type { RowMark } from "../rules/row-marks.ts";
import { Icon, KeyHint, Mark } from "./marks.tsx";
import { focusRailButton } from "./terminal-rail.tsx";

const close = createRef<HTMLButtonElement>();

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
  state: { text: string; mark: RowMark | null };
  /** Whether the next chord leaves the terminal or reaches it; null without a hint. */
  keys: "leave" | "reach" | null;
  /** The terminal stands beside the Overview. */
  beside: boolean;
};

export function ControlBar({ state, keys, beside }: ControlBarProps) {
  const { text, mark } = state;
  return (
    <div class="control-bar" id="control-bar">
      <span class="control-said">
        {mark && <Mark id="control-mark" mark={mark} />}
        <span
          class="control-state"
          id="control-state"
          role="status"
          title={text || undefined}
        >
          {text}
        </span>
      </span>
      <span class="control-keys" id="control-keys" hidden={!keys}>
        {keys === "leave" && (
          <KeyHint keys={["Alt", "`"]} label="back to Items" />
        )}
        {keys === "reach" && (
          <KeyHint keys={["i"]} label="or click to type here" />
        )}
      </span>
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
