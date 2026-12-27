/* What stands in the place of a closed Control view. */

import { createRef } from "preact";

import type { ShownState } from "../rules/session-state.ts";
import { currentSession, sessionShown } from "../sessions.ts";
import { Count, Icon, StateMark } from "./marks.tsx";

export type RailSnapshot = Pick<ShownState, "shape" | "tone" | "label" | "count">;

/* The rail of the session on screen. */
export function readRail(): RailSnapshot | null {
  const session = currentSession();
  if (!session) return null;
  const { shape, tone, label, count } = sessionShown(session);
  return { shape, tone, label, count };
}

const openButton = createRef<HTMLButtonElement>();

/* `state` is null while the Control view is not closed. */
export function TerminalRail({
  state,
  onOpen,
}: {
  state: RailSnapshot | null;
  onOpen: () => void;
}) {
  /* The shape of a state that is the count itself, which then says that state too. */
  const counted = state?.shape === "count";
  return (
    <section
      class="terminal-rail"
      id="terminal-rail"
      aria-label="Control view, closed"
      hidden={!state}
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
      <span class="rail-state" id="rail-state">
        {state && !counted && <StateMark shown={state} />}
        {state && state.count > 0 && (
          <Count count={state.count} state={counted ? state.label : undefined} />
        )}
      </span>
      <span class="rail-label">Terminal closed</span>
    </section>
  );
}

export function focusRailButton(): void {
  openButton.current?.focus({ preventScroll: true });
}
