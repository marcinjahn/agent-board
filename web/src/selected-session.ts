/* Which session is on screen and at which place, or whether the deploys are: choosing it by the
   address, following a session when it goes on under another id, and what becomes of a starting
   one. */

import { hashTarget } from "./address.ts";
import { readDeploys } from "./deploys-reading.ts";
import { hostReached } from "./host-reached.ts";
import { tellHistory } from "./page-history.ts";
import { setNote } from "./page.tsx";
import type { StartingSession, StartingSessionReply } from "./payloads.ts";
import { redraw, requestRedraw } from "./redraw.ts";
import { STARTING } from "./rules/fragment.ts";
import { str } from "./rules/notification-rules.ts";
import type { View } from "./rules/page-layout.ts";
import { landingAt, placeRemembered, viewOf } from "./rules/places.ts";
import type { Place } from "./rules/places.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import * as SessionStarting from "./rules/session-starting.ts";
import { forgetDelivered, handOverMessages } from "./sent-messages.ts";
import { getJson, startingName } from "./server.ts";
import { placeFacts } from "./session-places.ts";
import {
  currentSession,
  itemsShown,
  onBoard,
  sessionOf,
  startingListed,
} from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import type { ShownStartingSession } from "./stores/board.ts";
import * as DeploysStore from "./stores/deploys.ts";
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

function rememberedView(sid: string): View {
  if (startingName(sid) !== null) return "control";
  return Remembered.rememberedViews()[sid] === "control"
    ? "control"
    : "overview";
}

/* Where the session opens when nothing says at which place. */
export function rememberedPlace(sid: string): Place {
  return placeRemembered(rememberedView(sid), placeFacts(sid));
}

export function rememberPlace(sid: string, place: Place): void {
  const view = viewOf(place);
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

/* The address wins and its view is remembered. With one pane in sight an empty address is the
   sessions list; side by side the session or the deploys on screen stay, else the first session opens
   at the place remembered for it. A starting session in the address is shown even when the board does
   not list it: followStarting() finds out what became of it. */
export function chooseSession(): void {
  const wanted = hashTarget();
  if (wanted?.sid === null) {
    selectDeploys(wanted.entry);
    return;
  }
  const phone = LayoutStore.arrangement.value === "phone";
  if (phone && !wanted) {
    selectNone();
    return;
  }
  if (wanted && startingName(wanted.sid)) {
    selectSession(wanted.sid, wanted.place);
    return;
  }
  if (wanted && sessionOf(wanted.sid)) {
    rememberPlace(wanted.sid, wanted.place);
    selectSession(wanted.sid, wanted.place);
    return;
  }
  if (staysOnScreen()) return;
  if (phone) {
    tellHistory({ what: "corrected", address: null });
    selectNone();
    return;
  }
  const first = BoardStore.sessions.value.find(onBoard);
  if (!first) {
    selectNone();
    return;
  }
  const place = rememberedPlace(first.id);
  correctAddress(first.id, place);
  selectSession(first.id, place);
}

/* The same for the kept board, but only on screen: a board that may be out of date changes neither the
   address nor what is remembered. */
export function chooseOnKeptBoard(): void {
  const wanted = hashTarget();
  if (wanted?.sid === null) return selectDeploys(wanted.entry);
  if (wanted && (startingName(wanted.sid) || sessionOf(wanted.sid)))
    return selectSession(wanted.sid, wanted.place);
  if (LayoutStore.arrangement.value === "phone") return selectNone();
  if (staysOnScreen()) return;
  const first = BoardStore.sessions.value.find(onBoard);
  if (first) selectSession(first.id, rememberedPlace(first.id));
  else selectNone();
}

/* Whether what is on screen stays when the address names nothing that can be shown. */
function staysOnScreen(): boolean {
  const current = currentSession();
  if (current && !current.archived) return true;
  return DeploysStore.chosen.value && LayoutStore.arrangement.value !== "phone";
}

/* Gives what stays on screen its address, also what was chosen on the kept board once the first read
   leaves it there. */
export function addressWhatIsShown(): void {
  if (addressShown()) return;
  const sid = SelectionStore.sid.value;
  if (sid !== null) correctAddress(sid, SelectionStore.place.value);
  else if (DeploysStore.chosen.value)
    tellHistory({
      what: "corrected",
      address: { sid: null, entry: DeploysStore.opened.value },
    });
}

/* Has the address name what is on screen instead of what it names now. */
function correctAddress(sid: string, place: Place): void {
  tellHistory({ what: "corrected", address: { sid, place, item: null } });
}

/* Takes the reader off a place that the session on screen has no longer, or never had, though the
   address names it. */
export function leaveLostPlace(): void {
  const sid = SelectionStore.sid.value;
  if (sid === null || !sessionOf(sid)) return;
  const { place, corrected } = landingAt(
    SelectionStore.place.value,
    placeFacts(sid),
  );
  if (!corrected) return;
  SelectionStore.place.value = place;
  if (hashTarget()?.sid === sid && BoardStore.phase.value !== "kept")
    correctAddress(sid, place);
}

export function selectNone(): void {
  leaveDeploys();
  SelectionStore.place.value = "items";
  select(null);
}

export function selectSession(sid: string, place: Place): void {
  leaveDeploys();
  SelectionStore.place.value = place;
  select(sid);
}

/* The deploys are no session, so none is selected beside them. While the host is not reached, the
   queue is left to the next read of the board. */
export function selectDeploys(entry: string | null): void {
  SelectionStore.place.value = "items";
  select(null);
  DeploysStore.opened.value = entry;
  if (DeploysStore.chosen.value) return;
  DeploysStore.chosen.value = true;
  DeploysStore.deployedOpen.value = false;
  DeploysStore.deployedWhole.value = false;
  if (hostReached()) void readDeploys();
}

function leaveDeploys(): void {
  DeploysStore.chosen.value = false;
  DeploysStore.opened.value = null;
  DeploysStore.confirming.value = null;
  DeploysStore.refusals.value = {};
}

function select(sid: string | null): void {
  const left = SelectionStore.sid.value;
  if (sid === left) return;
  if (left !== null) forgetDelivered(left);
  SelectionStore.startingShown.value =
    sid && startingName(sid) ? shownStarting(sid) : null;
  SelectionStore.sid.value = sid;
  readItems();
  SelectionStore.cursor.value = null;
  SelectionStore.finishedOpen.value = [];
  SelectionStore.finishedWhole.value = [];
  SelectionStore.confirmArchive.value = null;
  SelectionStore.archiveFailed.value = null;
  SelectionStore.tagFailed.value = null;
  SelectionStore.windowSaid.value = null;
}

/* Takes the items of the selected session as they are to be shown. */
export function readItems(): void {
  const sid = SelectionStore.sid.value;
  SelectionStore.items.value = sid === null ? [] : itemsShown(sid);
}

/* Whether the board on the page has what the address names, if it names anything. */
export function addressKnown(): boolean {
  const target = hashTarget();
  if (!target || target.sid === null) return true;
  const { sid } = target;
  return (
    startingName(sid) !== null ||
    !!sessionOf(sid) ||
    SessionFollow.target(
      sid,
      BoardStore.sessions.value,
      BoardStore.moved.value,
    ) !== null
  );
}

/* Whether what is on screen is what the address names. */
export function addressShown(): boolean {
  const target = hashTarget();
  const sid = SelectionStore.sid.value;
  const deploys = DeploysStore.chosen.value;
  if (!target) return sid === null && !deploys;
  if (target.sid === null)
    return deploys && target.entry === DeploysStore.opened.value;
  return target.sid === sid && target.place === SelectionStore.place.value;
}

export function showAddressed(): void {
  followSession(false);
  chooseSession();
  /* Beside the list, an empty address leaves what is on screen. */
  if (!hashTarget()) addressWhatIsShown();
  redraw();
  followStarting(null);
}

/* ---------- following a session to another id ---------- */

/* Takes the session on screen to its new sid after /clear or a resume, or holds its terminal
   while the session is between the old sid's end and the new one's start. */
export function followSession(fromPoll: boolean): void {
  const address = hashTarget();
  if (address?.sid === null) {
    SelectionStore.held.value = null;
    return;
  }
  const sid = address?.sid ?? SelectionStore.sid.value;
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
    place: address?.place ?? SelectionStore.place.value,
    sessions: BoardStore.sessions.value,
    moved: BoardStore.moved.value,
    terminalShown:
      (!!terminal &&
        TerminalStore.controlSid.value === sid &&
        TerminalStore.controlState.value === "live") ||
      address?.place === "control",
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
  handOverSession(sid, decision.sid, decision.place);
}

/* Puts `to` on screen in the place of `from`, the id the same session host had until now: the
   address follows, and the terminal of `from` closes without giving the session size up. */
function handOverSession(from: string, to: string, place: Place): void {
  if (hashTarget()?.sid === from) correctAddress(to, place);
  handOverTerminal(from, to);
  handOverMessages(from, to);
  selectSession(to, place);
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
    ...(entry.withoutWindow && { withoutWindow: true }),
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
    rememberPlace(decision.sid, "control");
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
  if (shown.asking || BoardStore.phase.value === "kept") return;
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
