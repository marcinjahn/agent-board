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

export type OverviewMessage =
  | { form: "box"; session: ListedSession }
  | {
      form: "line";
      sid: string;
      text: string;
      /** The session has a Control view, which the line leads to. */
      leadsToControl: boolean;
    };

/* Null where neither belongs: the Control view in sight has a box of its own, and of a live session
   that says nothing of messages the server is older than they are. */
export function readOverviewMessage(shown: ShownViews): OverviewMessage | null {
  const session =
    BoardStore.phase.value === "ready" ? currentSession() : undefined;
  if (!session || session.starting || session.unreadable) return null;
  if (!shown.overview || shown.control) return null;
  const line = { form: "line", sid: session.id } as const;
  if (isEnded(session)) {
    const text = reasonNotInHeader(session);
    return text ? { ...line, text, leadsToControl: false } : null;
  }
  if (session.takesMessages) return { form: "box", session };
  return session.takesMessages === false
    ? {
        ...line,
        text: "This session takes no messages from the board.",
        leadsToControl: controlState(session) === "live",
      }
    : null;
}

/* Side by side the header itself tells why there is no terminal. */
function reasonNotInHeader(session: ListedSession): string {
  if (LayoutStore.arrangement.value !== "phone") return "";
  const standing = sessionStanding(session, sessionShown(session));
  return saysEnd(session, standing) ? "" : whyNoTerminal(session);
}
