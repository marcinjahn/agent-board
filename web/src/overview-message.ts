/* What stands at the foot of the Overview for messages to the session on screen: the message box, or
   a line that says why there is none. */

import { saysEnd } from "./components/session-header.tsx";
import type { ShownViews } from "./rules/page-layout.ts";
import { sessionStanding } from "./session-standing.ts";
import {
  controlState,
  currentSession,
  isEnded,
  sessionShown,
  whyNoTerminal,
} from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as LayoutStore from "./stores/layout.ts";

export type OverviewMessage = { session: ListedSession } & (
  | { form: "box" }
  | {
      form: "line";
      text: string;
      /** The session has a Control view, which the line leads to. */
      leadsToControl: boolean;
    }
  /** Neither: only the messages that did not arrive are left to show. */
  | { form: "none" }
);

/* Null where nothing of messages belongs: the Control view in sight has a box of its own. */
export function readOverviewMessage(shown: ShownViews): OverviewMessage | null {
  const session =
    BoardStore.phase.value === "ready" ? currentSession() : undefined;
  if (!session || session.starting) return null;
  if (!shown.overview || shown.control) return null;
  if (session.unreadable) return { form: "none", session };
  if (isEnded(session)) {
    const text = reasonNotInHeader(session);
    return text
      ? { form: "line", session, text, leadsToControl: false }
      : { form: "none", session };
  }
  if (session.takesMessages) return { form: "box", session };
  /* A server that says nothing of messages is older than they are. */
  if (session.takesMessages === undefined) return { form: "none", session };
  return {
    form: "line",
    session,
    text: "This session takes no messages from the board.",
    leadsToControl: controlState(session) === "live",
  };
}

/* Side by side the header itself tells why there is no terminal. */
function reasonNotInHeader(session: ListedSession): string {
  if (LayoutStore.arrangement.value !== "phone") return "";
  const standing = sessionStanding(session, sessionShown(session));
  return saysEnd(session, standing) ? "" : whyNoTerminal(session);
}
