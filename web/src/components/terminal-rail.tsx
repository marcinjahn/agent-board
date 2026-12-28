/* What stands in the place of a closed Control view. */

import { createRef } from "preact";

import { CONTROL_MARKS } from "../control-view.ts";
import { markClass } from "../marks.ts";
import { Icon } from "./marks.tsx";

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
      <span
        class={markClass(CONTROL_MARKS.none)}
        id="rail-mark"
        role="img"
        aria-label="Not connected"
        title="Not connected"
      >
        <Icon name={CONTROL_MARKS.none.shape} />
      </span>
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
