/* What the page says in place of a session, below the header. */

import {
  endedSessions,
  listInSight,
  startingOver,
  tabbedSessions,
} from "../sessions.ts";
import type { ListedSession } from "../sessions.ts";
import * as BoardStore from "../stores/board.ts";
import * as LayoutStore from "../stores/layout.ts";
import { Icon } from "./marks.tsx";

export type PageState = "loading" | "starting" | "all-ended" | "no-sessions";

/* Null where there is a session to show, or a sessions list with rows in place of one. */
export function readPageState(
  session: ListedSession | null | undefined,
): PageState | null {
  if (BoardStore.phase.value === "loading") return "loading";
  if (session) return isStartingOnDesk(session) ? "starting" : null;
  if (listInSight() && tabbedSessions().length) return null;
  return endedSessions().length ? "all-ended" : "no-sessions";
}

/* Elsewhere the room is the terminal's, and the header or the bar names the session. */
function isStartingOnDesk(session: ListedSession): boolean {
  return (
    !!session.starting &&
    !startingOver(session.id) &&
    LayoutStore.arrangement.value === "desk"
  );
}

export function PageStateText({ state }: { state: PageState }) {
  return <div class="blank">{textOf(state)}</div>;
}

function textOf(state: PageState) {
  if (state === "loading")
    return (
      <p class="empty loading">
        <span class="mark" aria-hidden="true">
          <Icon name="dotted" />
        </span>
        Loading sessions…
      </p>
    );
  if (state === "starting")
    return (
      <p class="goal">
        This session is starting. What it reports will appear here.
      </p>
    );
  if (state === "all-ended")
    return (
      <>
        <h1>No open sessions</h1>
        <p class="goal">
          Sessions whose Claude Code has ended are hidden. Bring them back with
          the “ended” button among the sessions.
        </p>
      </>
    );
  return (
    <>
      <h1>No sessions on this board yet</h1>
      <p class="goal">
        Start one with New session, or with <code>agent-board launch</code> in a
        terminal. Its queue of things you need to do, decide and merge will
        appear here.
      </p>
    </>
  );
}
