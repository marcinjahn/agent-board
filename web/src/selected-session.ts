/* Which session is on screen and in which view: choosing it by the address, following it when it
   goes on under another id, and what becomes of a starting one. */

import { hashTarget, showFragment } from "./address.ts";
import { setNote } from "./page.tsx";
import type { StartingSession, StartingSessionReply } from "./payloads.ts";
import { str } from "./rules/notification-rules.ts";
import type { View } from "./rules/page-layout.ts";
import { redraw, requestRedraw } from "./redraw.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import * as SessionStarting from "./rules/session-starting.ts";
import { STARTING, getJson, startingName } from "./server.ts";
import {
  currentSession,
  itemsShown,
  onBoard,
  sessionOf,
  startingListed,
} from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import type { ShownStartingSession } from "./stores/board.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as Remembered from "./stores/remembered.ts";
import * as SelectionStore from "./stores/selection.ts";
import type { StartingShown } from "./stores/selection.ts";
import * as StartFormStore from "./stores/start-form.ts";
import * as TerminalStore from "./stores/terminal.ts";
import {
  handOverTerminal,
  resumeTerminal,
  showTerminalState,
  terminalConnection,
} from "./terminal.ts";

/* ---------- the remembered views ---------- */

export function rememberedView(sid: string): View {
  if (startingName(sid) !== null) return "control";
  return Remembered.rememberedViews()[sid] === "control"
    ? "control"
    : "overview";
}

export function rememberView(sid: string, view: View): void {
  if (rememberedView(sid) === view) return;
  const views = Remembered.rememberedViews();
  if (view === "control") views[sid] = "control";
  else delete views[sid];
  Remembered.storeViews(views);
}

export function forgetViewsOfOtherSessions(): void {
  const views = Remembered.rememberedViews();
  const known = BoardStore.sessions.value.map((s) => s.id);
  const gone = Object.keys(views).filter((sid) => !known.includes(sid));
  if (!gone.length) return;
  gone.forEach((sid) => delete views[sid]);
  Remembered.storeViews(views);
}

/* ---------- choosing ---------- */

/* The address wins and its view is remembered. With one pane in sight an address without a session
   is the sessions list; elsewhere the session on screen stays, else the first one opens in the view
   remembered for it. A starting session in the address is shown even when the board does not list
   it: followStarting() finds out what became of it. */
export function chooseSession(): void {
  const wanted = hashTarget();
  const phone = LayoutStore.arrangement.value === "phone";
  if (phone && !wanted.sid) {
    selectSession(null, "overview");
    return;
  }
  if (startingName(wanted.sid)) {
    selectSession(wanted.sid, "control");
    return;
  }
  const addressed = sessionOf(wanted.sid);
  if (addressed) {
    rememberView(addressed.id, wanted.view);
    selectSession(addressed.id, wanted.view);
    return;
  }
  const current = currentSession();
  if (current && !current.archived) {
    selectSession(current.id, SelectionStore.view.value);
    return;
  }
  if (phone) {
    showFragment(null, "overview");
    selectSession(null, "overview");
    return;
  }
  const first = BoardStore.sessions.value.find(onBoard);
  if (!first) {
    selectSession(null, "overview");
    return;
  }
  const view = rememberedView(first.id);
  showFragment(first.id, view);
  selectSession(first.id, view);
}

export function selectSession(sid: string | null, view: View): void {
  SelectionStore.view.value = view;
  if (sid === SelectionStore.sid.value) return;
  SelectionStore.startingShown.value =
    sid && startingName(sid) ? shownStarting(sid) : null;
  SelectionStore.sid.value = sid;
  readItems();
  SelectionStore.cursor.value = null;
  SelectionStore.doneOpen.value = false;
  SelectionStore.finishedPrsOpen.value = false;
  SelectionStore.confirmArchive.value = null;
}

/* Takes the items of the selected session as they are to be shown. */
export function readItems(): void {
  const sid = SelectionStore.sid.value;
  SelectionStore.items.value = sid === null ? [] : itemsShown(sid);
}

/* Whether the board on the page has what the address names, if it names anything. */
export function addressKnown(): boolean {
  const { sid } = hashTarget();
  return (
    !sid ||
    startingName(sid) !== null ||
    !!sessionOf(sid) ||
    SessionFollow.target(
      sid,
      BoardStore.sessions.value,
      BoardStore.moved.value,
    ) !== null
  );
}

export function showAddressed(): void {
  followSession(false);
  chooseSession();
  redraw();
  followStarting(null);
}

/* ---------- following a session to another id ---------- */

/* Takes the session on screen to its new sid after /clear or a resume, or holds its terminal
   while the session is between the old sid's end and the new one's start. */
export function followSession(fromPoll: boolean): void {
  const address = hashTarget();
  const sid = address.sid || SelectionStore.sid.value;
  if (!sid) {
    SelectionStore.held.value = null;
    return;
  }
  const open = TerminalStore.terminal.value;
  const terminal = open?.sid === sid ? open : null;
  const held = SelectionStore.held.value;
  const heldPolls = held?.sid === sid ? held.polls : 0;
  const decision = SessionFollow.decide({
    sid,
    view: address.sid ? address.view : SelectionStore.view.value,
    sessions: BoardStore.sessions.value,
    moved: BoardStore.moved.value,
    terminalShown:
      (!!terminal &&
        TerminalStore.controlSid.value === sid &&
        TerminalStore.controlState.value === "live") ||
      (address.sid === sid && address.view === "control"),
    connectionOpen: !!terminal && terminal.connected,
    endedByConnection: TerminalStore.terminalEnded.value === sid,
    heldPolls,
  });
  if (decision.action === "hold") {
    if (fromPoll) SelectionStore.held.value = { sid, polls: heldPolls + 1 };
    return;
  }
  SelectionStore.held.value = null;
  if (decision.action !== "follow") return;
  const views = Remembered.rememberedViews();
  if (Object.hasOwn(views, sid)) {
    views[decision.sid] = views[sid];
    delete views[sid];
    Remembered.storeViews(views);
  }
  handOverSession(sid, decision.sid, decision.view);
}

/* Puts `to` on screen in the place of `from`, the id the same session host had until now: the
   address follows, and the terminal of `from` closes without giving the session size up. */
function handOverSession(from: string, to: string, view: View): void {
  if (hashTarget().sid === from) showFragment(to, view);
  handOverTerminal(from, to);
  selectSession(to, view);
}

/* ---------- a starting session ---------- */

/* A starting session in the shape the Control view takes a session in. It has no board, so it
   is kept out of the sessions of the board. */
export function startingSession(
  entry: Pick<StartingSession, "name"> & Partial<StartingSession>,
): ShownStartingSession {
  const name = str(entry.name);
  return {
    id: STARTING + name,
    displayedTitle: name,
    starting: true,
    live: true,
    controllable: true,
    directory: str(entry.directory),
  };
}

function listedStarting(id: string): ShownStartingSession | undefined {
  return BoardStore.starting.value.find((s) => s.id === id);
}

/* What the page keeps of a starting session from when it is selected until it is left. */
function shownStarting(id: string): StartingShown {
  return {
    session:
      listedStarting(id) ?? startingSession({ name: startingName(id) ?? "" }),
    ended: null,
    over: null,
    asking: null,
  };
}

function changeStartingShown(change: Partial<StartingShown>): void {
  const shown = SelectionStore.startingShown.value;
  if (shown) SelectionStore.startingShown.value = { ...shown, ...change };
}

/* Takes what the board says of the starting session on screen; one that left the board stays as it
   was. */
export function readStartingShown(): void {
  const shown = SelectionStore.startingShown.value;
  if (shown)
    changeStartingShown({
      session: listedStarting(shown.session.id) ?? shown.session,
    });
}

/* Its terminal said that the starting session `id` ended. */
export function startingSessionEnded(id: string, exitCode: unknown): void {
  if (SelectionStore.startingShown.value?.session.id !== id) return;
  changeStartingShown({
    ended: { exitCode: typeof exitCode === "number" ? exitCode : null },
  });
  followStarting(null);
}

/* Decides what becomes of the starting session on screen. `lookup` is what the board server
   just answered about its name, null when it was not asked. */
export function followStarting(lookup: StartingSessionReply | null): void {
  const shown = SelectionStore.startingShown.value;
  if (!shown) return;
  const { id } = shown.session;
  const name = startingName(id) ?? "";
  const decision = SessionStarting.decide({
    listed: startingListed(id),
    lookup: lookup && { sid: lookup.sid, running: lookup.running },
    sidLive:
      !!lookup &&
      BoardStore.sessions.value.some((s) => s.id === lookup.sid && s.live),
    connection: terminalConnection(id),
    ended: shown.ended,
  });
  if (decision.action === "ask") {
    lookUpStarting(shown);
  } else if (decision.action === "follow") {
    const made = StartFormStore.startsMade.value[id];
    rememberView(decision.sid, "control");
    handOverSession(id, decision.sid, "control");
    requestRedraw();
    noteStarted(
      name,
      made ? made.asked : shown.session.directory,
      lookup?.directory ?? "",
    );
  } else if (decision.action === "ended") {
    changeStartingShown({ ended: { exitCode: decision.exitCode } });
    const ended = "ended before it registered";
    const known = decision.exitCode !== null;
    showStartingOver({
      line:
        name +
        " " +
        ended +
        (known ? " (exit status " + decision.exitCode + ")" : ""),
      brief: ended + (known ? " (" + decision.exitCode + ")" : ""),
    });
  } else if (decision.action === "forgotten") {
    showStartingOver({
      line:
        "the board server no longer knows " +
        name +
        "; it may still run: agent-board list shows it, agent-board attach " +
        name +
        " joins it, agent-board kill " +
        name +
        " ends it",
      brief: "no longer known; see the menu",
    });
  } else {
    showStartingOver(null);
    resumeTerminal(id);
  }
}

/* A failed lookup decides nothing: the next poll asks again. */
function lookUpStarting(shown: StartingShown): void {
  if (shown.asking) return;
  const asking = {};
  changeStartingShown({ asking });
  getJson("start/" + encodeURIComponent(startingName(shown.session.id) ?? ""))
    .then(
      (reply) => {
        const found = reply as Partial<StartingSessionReply>;
        return {
          sid: str(found.sid) || null,
          running: found.running !== false,
          directory: str(found.directory),
        };
      },
      () => null,
    )
    .then((lookup) => {
      /* The session may have been left meanwhile, and even selected again. */
      if (SelectionStore.startingShown.value?.asking !== asking) return;
      changeStartingShown({ asking: null });
      if (lookup) followStarting(lookup);
    });
}

function showStartingOver(over: StartingShown["over"]): void {
  const shown = SelectionStore.startingShown.value;
  if (!shown || shown.over?.line === over?.line) return;
  changeStartingShown({ over });
  showTerminalState(shown.session.id);
  requestRedraw();
}

/* What the user should know about a started session once it has registered. */
function noteStarted(name: string, asked: string, directory: string): void {
  if (directory && directory !== asked) setNote(name + " runs in " + directory);
}
