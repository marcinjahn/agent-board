/* What stands in the place of a closed Control view. */

import { createRef } from "preact";

import { CONTROL_MARKS } from "../control-view.ts";
import { Icon, Mark } from "./marks.tsx";

const openButton = createRef<HTMLButtonElement>();

export function TerminalRail({
  closed,
  onOpen,
}: {
  closed: boolean;
  onOpen: () => void;
}) {
  return (
    <section
      class="terminal-rail"
      id="terminal-rail"
      aria-label="Control view, closed"
      hidden={!closed}
    >
      <button
        ref={openButton}
        type="button"
        class="btn"
        id="terminal-open"
        aria-label="Open the terminal"
        title="Open the terminal"
        onClick={onOpen}
      >
        <Icon name="terminal-open" />
      </button>
      {/* A closed Control view has no connection. */}
      <Mark id="rail-mark" mark={CONTROL_MARKS.none} label="Not connected" />
    </section>
  );
}

export function focusRailButton(): void {
  openButton.current?.focus({ preventScroll: true });
}

export function terminalRailHasFocus(): boolean {
  return (
    openButton.current !== null && openButton.current === document.activeElement
  );
}
