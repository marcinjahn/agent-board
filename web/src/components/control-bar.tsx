/* The bar over the terminal beside or without the Overview: how the terminal is doing, whose the
   keyboard is, and how to join a session that no window shows. Below the bar of a phone only the
   last of these is shown. */

import { createRef } from "preact";

import { closeControlView } from "../layout.ts";
import type { RowMark } from "../rules/row-marks.ts";
import * as LayoutStore from "../stores/layout.ts";
import { CommandToCopy } from "./command-to-copy.tsx";
import { Icon, KeyHint, Mark } from "./marks.tsx";
import { focusRailButton } from "./terminal-rail.tsx";

const bar = createRef<HTMLDivElement>();
const close = createRef<HTMLButtonElement>();

export function observeControlBar(observer: ResizeObserver): void {
  if (bar.current) observer.observe(bar.current);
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
  state: { text: string; mark: RowMark | null };
  /** Whether the next chord leaves the terminal or reaches it; null without a hint. */
  keys: "leave" | "reach" | null;
  /** The terminal stands beside the Overview. */
  beside: boolean;
  /** What `agent-board attach` takes for a starting session that no window shows, else "". */
  attachName: string;
};

export function ControlBar({
  state,
  keys,
  beside,
  attachName,
}: ControlBarProps) {
  const { text, mark } = state;
  return (
    <div class="control-bar" id="control-bar" ref={bar}>
      <span class="control-said">
        {mark && <Mark id="control-mark" mark={mark} />}
        <span class="control-state" id="control-state" role="status">
          {text}
        </span>
      </span>
      <span class="control-keys" id="control-keys" hidden={!keys}>
        {keys === "leave" && (
          <KeyHint keys={["Alt", "`"]} label="back to Overview" />
        )}
        {keys === "reach" &&
          (LayoutStore.fine.value ? (
            <KeyHint keys={["i"]} label="or click to type here" />
          ) : (
            <KeyHint keys={[]} label="tap to type here" />
          ))}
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
      {attachName && (
        <div class="control-join hint">
          <CommandToCopy
            key={attachName}
            id="starting-attach"
            buttonId="starting-attach-copy"
            name={attachName}
          >
            {" "}
            joins it from a terminal
          </CommandToCopy>
        </div>
      )}
    </div>
  );
}
