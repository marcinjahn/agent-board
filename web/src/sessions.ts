/* What the stores say of the sessions: which there are, which have a row, what each shows and how
   much of it waits for the user. */

import { boardNow } from "./kept-clock.ts";
import type { Item, Session } from "./payloads.ts";
import * as ItemRules from "./rules/item-rules.ts";
import * as MirroredItems from "./rules/mirrored-items.ts";
import {
  isEnded,
  needsYou as needingUser,
  onBoard,
  reportsToRead as toRead,
} from "./rules/notification-rules.ts";
import { isSilenced, pauseOf } from "./rules/paused-and-silenced.ts";
import { changed } from "./rules/pending-change.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import { SESSION_GROUPS, sessionRow } from "./rules/session-groups.ts";
import type { SessionRow } from "./rules/session-groups.ts";
import * as SessionState from "./rules/session-state.ts";
import { sessionTag } from "./rules/session-tag.ts";
import type { SessionTag } from "./rules/session-tag.ts";
import { startingName } from "./server.ts";
import * as BoardStore from "./stores/board.ts";
import * as DeploysStore from "./stores/deploys.ts";
import * as EndingStore from "./stores/ending.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as RowStore from "./stores/rows.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as TerminalStore from "./stores/terminal.ts";

export {
  displayedTitle,
  isEnded,
  onBoard,
} from "./rules/notification-rules.ts";

/* A session of the board, a starting one or one whose board could not be read. */
export type ListedSession = Pick<Session, "id" | "live"> &
  Partial<Session> & {
    starting?: true;
    withoutWindow?: true;
    unreadable?: string;
  };

export function startingListed(id: string): boolean {
  return BoardStore.starting.value.some((s) => s.id === id);
}

/* The starting sessions of the board, and the one on screen after it left the board. */
export function startingSessions(): ListedSession[] {
  const shown = SelectionStore.startingShown.value;
  return !shown || startingListed(shown.session.id)
    ? BoardStore.starting.value
    : [...BoardStore.starting.value, shown.session];
}

/* Why the terminal of this starting session may not be connected again, or null. */
export function startingOver(id: string) {
  const shown = SelectionStore.startingShown.value;
  return shown && shown.session.id === id ? shown.over : null;
}

/* The session or the starting session with this id. */
export function sessionOf(id: string | null): ListedSession | undefined {
  const all: ListedSession[] = BoardStore.sessions.value;
  return all.concat(startingSessions()).find((s) => s.id === id);
}

export function currentSession(): ListedSession | undefined {
  return sessionOf(SelectionStore.sid.value);
}

/* Whether the sessions list is the page on screen, a level above the sessions and the deploys. In
   the side-by-side layout it stands beside them. */
export function listInSight(): boolean {
  return (
    LayoutStore.arrangement.value === "phone" &&
    SelectionStore.sid.value === null &&
    !DeploysStore.chosen.value
  );
}

/* Sessions that left the list when they ended and can be brought back; archived ones stay gone, and
   paused ones never leave it. */
export function endedSessions(): ListedSession[] {
  const all: ListedSession[] = BoardStore.sessions.value;
  return all.filter(
    (s) =>
      s.id !== SelectionStore.sid.value &&
      !s.archived &&
      isEnded(s) &&
      !pauseOf(s),
  );
}

export function visibleSessions(): ListedSession[] {
  const all: ListedSession[] = BoardStore.sessions.value;
  return all.filter(
    (s) =>
      s.id === SelectionStore.sid.value ||
      onBoard(s) ||
      (!s.archived && (SelectionStore.showEnded.value || !!pauseOf(s))),
  );
}

/* Every session with a row, in the order the rows have within a group. A session that is being
   resumed has the row, and the starting session that it is until then has none. */
export function tabbedSessions(): ListedSession[] {
  const all: ListedSession[] = BoardStore.sessions.value;
  const resumed = all.map((s) => s.resuming?.name);
  return visibleSessions().concat(
    startingSessions().filter((s) => !resumed.includes(startingName(s.id))),
  );
}

export type RowOfSession = SessionRow &
  SessionState.WaitingCount & {
    session: ListedSession;
    tag: SessionTag | null;
    /** It stands in "Waiting for you" and calls for the user, see callsForUser(). */
    calls: boolean;
  };

/* The tag the user gave last, also before the board on the page has it. */
export function tagShown(session: ListedSession): SessionTag | null {
  const pending = RowStore.pendingTags.value[session.id];
  return pending ? pending.tag : sessionTag(session.tag);
}

/* The session, silenced or not as the user chose last, also before the board on the page has it. */
export function withSilenceShown<
  Shown extends Pick<Session, "id" | "silenced">,
>(session: Shown): Shown {
  const pending = RowStore.pendingSilences.value[session.id];
  if (!pending || pending.silenced === isSilenced(session)) return session;
  return {
    ...session,
    silenced: pending.silenced ? { since: pending.at } : undefined,
  };
}

export function silenceShown(session: ListedSession): boolean {
  return isSilenced(withSilenceShown(session));
}

/* Whether what waits in the session is to call for the user, in every number of what waits. */
export function callsForUser(session: ListedSession): boolean {
  return onBoard(session) && !silenceShown(session);
}

/* How `session`, of which `shown` is shown, stands in the sessions list. `mark` is its row's there
   and `railMark` the rail's. Both take account of open items, so they may differ from the mark of
   the state, which stands beside the state's words. */
export function rowOfSession(
  session: ListedSession,
  shown: SessionState.ShownState,
): SessionRow {
  return sessionRow({
    ...shown,
    unreadable: !!session.unreadable,
    initiative: session.initiative,
    session: withSilenceShown(session),
  });
}

/* The rows of the sessions list from top to bottom, group by group. */
export function sessionRows(): RowOfSession[] {
  const rows = tabbedSessions().map((session) => {
    const shown = sessionShown(session);
    const row = rowOfSession(session, shown);
    return {
      session,
      count: shown.count,
      toRead: shown.toRead,
      tag: tagShown(session),
      calls: row.group === "waiting" && callsForUser(session),
      ...row,
    };
  });
  return SESSION_GROUPS.flatMap(({ name }) =>
    rows.filter((row) => row.group === name),
  );
}

/* The list at the side is there also for one session. */
export function tabsWanted(): boolean {
  return tabbedSessions().length > 0 || endedSessions().length > 0;
}

/* The stored items of the session as the page shows them: those of the board, each as a pending
   change of the user's leaves it. What a hub stores of a deployment is no item to show, because the
   deploys have the queue. */
export function itemsShown(sid: string): Item[] {
  const stored = BoardStore.itemsBy.value[sid] || [];
  const items = stored.some(isOfDeployment)
    ? stored.filter((item) => !isOfDeployment(item))
    : stored;
  const pending = RowStore.pending.value;
  const changeOf = ({ id }: Item) => pending[SessionFollow.itemKey(sid, id)];
  if (!items.some(changeOf)) return items;
  return items.map((item) => {
    const change = changeOf(item);
    return change ? changed(item, change) : item;
  });
}

function isOfDeployment({ kind }: Item): boolean {
  return kind === "deploy";
}

/* The stored items that need the user. */
export function needsYou(session: ListedSession): Item[] {
  return needingUser(itemsShown(session.id));
}

/* The stored reports the user has neither read nor replied to. */
export function reportsToRead(session: ListedSession): Item[] {
  return toRead(itemsShown(session.id));
}

/* The part of waitingCount() that the place Inbox lists: the stored items of needsYou(), which
   alone are handed back and delivered, the open mirrored items and the reports to read. Nothing
   waits in a paused session that is not running. */
export function listedCount(session: ListedSession): SessionState.WaitingCount {
  if (pauseOf(session)?.notRunning) return { count: 0, toRead: 0 };
  const toRead = reportsToRead(session).length;
  const dialogs = MirroredItems.open(session, isEnded(session)).length;
  return { count: needsYou(session).length + dialogs + toRead, toRead };
}

/* How much of `session` waits for the user, as the counts of a whole session show it: what
   listedCount() has and one for a turn that stopped on an error while the session is on the
   board. */
export function waitingCount(
  session: ListedSession,
): SessionState.WaitingCount {
  const { count, toRead } = listedCount(session);
  const stops =
    !pauseOf(session)?.notRunning &&
    onBoard(session) &&
    SessionState.isStoppedOnError(session.derivedState)
      ? 1
      : 0;
  return { count: count + stops, toRead };
}

/* How much waits in all sessions that call for the user, and among the deploys. */
export function needsYouCount(): number {
  const all: ListedSession[] = BoardStore.sessions.value;
  return all
    .filter(callsForUser)
    .reduce(
      (sum, s) => sum + waitingCount(s).count,
      DeploysStore.summary.value?.waiting ?? 0,
    );
}

export type EndStage = "ending" | "confirming" | "idle";

/* Where the ending of `session` stands. */
export function endStage(session: ListedSession): EndStage {
  if (
    EndingStore.endRequests.value[session.id] ||
    session.ending?.state === "ending"
  )
    return "ending";
  return EndingStore.endConfirm.value === session.id ? "confirming" : "idle";
}

/* What the page shows of the state of `session`, from SessionState.shown(). Its `ending` fact
   is only what the board or a request under way says: a failure that the page alone knows of
   stands at the End session control only. */
export function sessionShown(session: ListedSession): SessionState.ShownState {
  const ended = isEnded(session);
  const ending = session.ending?.state;
  /* An end the board reports while the session is still listed as live is not over yet. */
  const underWay =
    endStage(session) === "ending" || (ending === "ended" && !ended);
  const deliveries = itemsShown(session.id).map((item) =>
    ItemRules.answerDelivery(item, session),
  );
  return SessionState.shown(session, {
    ended: ended,
    ending: underWay ? "ending" : ending === "failed" ? "failed" : null,
    over: !!startingOver(session.id),
    needsYou: needsYou(session).length,
    ...waitingCount(session),
    deliveries: deliveries.filter((delivery) => delivery !== null),
    now: boardNow(),
  });
}

/* What the Control view of `session` can show: its terminal, or why there is none. */
export function controlState(
  session: ListedSession,
): "unlinked" | "ended" | "live" {
  const terminalEnded = TerminalStore.terminalEnded.value === session.id;
  if (SelectionStore.held.value?.sid === session.id && !terminalEnded)
    return "live";
  if (isEnded(session) || terminalEnded || session.ending?.state === "ended")
    return "ended";
  return session.controllable ? "live" : "unlinked";
}

/* Why `session` has no terminal to show, or "": one that is being resumed or whose pause outlives its
   Claude Code has not ended for the user. */
export function whyNoTerminal(session: ListedSession): string {
  const state = controlState(session);
  if (state === "ended" && (session.resuming || pauseOf(session)?.notRunning))
    return "";
  if (state === "unlinked")
    return "This session has not reported its terminal to the board yet, so it cannot be reached here.";
  return state === "ended" ? "This session has ended." : "";
}

/* Whether the session on screen has a terminal to show. */
export function controlLive(): boolean {
  const session =
    BoardStore.phase.value === "ready" ? currentSession() : undefined;
  return !!session && !session.unreadable && controlState(session) === "live";
}

/* Whether the session on screen has its terminal beside the Overview, open or closed. */
export function hasBesideTerminal(): boolean {
  const { overview, control, controlRail } = LayoutStore.shown.value;
  return overview && (control || controlRail) && controlLive();
}

/* How many sessions in "Waiting for you" call for the user, without the selected one. */
export function otherSessionsWaiting(): number {
  return sessionRows().filter(
    ({ calls, session }) => calls && session.id !== SelectionStore.sid.value,
  ).length;
}
