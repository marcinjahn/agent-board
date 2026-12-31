/* The terminal of the open Control view, with its WebSocket to the session's terminal. It
   reconnects until the view closes or the session ends. */

import type { Terminal } from "@xterm/xterm";
import xterm from "@xterm/xterm/lib/xterm.js";

import { fillFrame } from "./components/terminal-frame.tsx";
import {
  CONTROL_MARKS,
  inputsNow,
  leaveTerminal,
  showControlState,
  showTerminalKeys,
} from "./control-view.ts";
import { cssValue } from "./css-values.ts";
import { closeImageLine, openImageLine } from "./image-line.ts";
import { cutAdjustment, drawBar, drawControl } from "./page.tsx";
import { redraw } from "./redraw.ts";
import { isReport, PasteKey } from "./rules/image-attach.ts";
import type { RowMark } from "./rules/row-marks.ts";
import * as PageLayout from "./rules/page-layout.ts";
import { TerminalQueue } from "./rules/terminal-queue.ts";
import * as TerminalSize from "./rules/terminal-size.ts";
import { startingSessionEnded } from "./selected-session.ts";
import { startingName, terminalTicket, terminalUrl } from "./server.ts";
import {
  controlState,
  sessionOf,
  startingListed,
  startingOver,
} from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as PairingStore from "./stores/pairing.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as TerminalStore from "./stores/terminal.ts";
import type { OpenTerminal } from "./stores/terminal.ts";
import {
  CTRL_V,
  pressKey,
  sendAside,
  sendInput,
  sendTerminal,
} from "./terminal-input.ts";
import { sizeFont, terminalTheme } from "./terminal-look.ts";
import { answerQueriesOnlyAsResponder } from "./terminal-queries.ts";
import {
  fittingSize,
  placeTerminal,
  rescaleTerminal,
} from "./terminal-room.ts";

const RETRY_S = [1, 2, 4, 8, 10] as const;
const SILENT_MS = 10000;

/* ---------- opening and closing ---------- */

export function openTerminal(sid: string): OpenTerminal {
  const scaled = document.createElement("div");
  scaled.className = "terminal-scaled";
  fillFrame(scaled);
  const term = new xterm.Terminal({
    vtExtensions: { kittyKeyboard: true },
    scrollback: 5000,
    fontFamily: cssValue("--terminal-font"),
    theme: terminalTheme(),
    cursorBlink: false,
  });
  const open: OpenTerminal = {
    sid,
    term,
    scaled,
    scale: 1,
    frameRoom: Infinity,
    cut: false,
    socket: null,
    ticketAsk: null,
    connected: false,
    responder: false,
    retries: 0,
    retryTimer: 0,
    silenceTimer: 0,
    queue: followOutput(term, () => open),
    size: followSize(term, () => open),
    line: null,
    pasteKey: null,
    pastingPath: false,
  };
  sizeFont(term);
  term.open(scaled);
  term.attachCustomKeyEventHandler((event) => takesKey(open, event));
  if (BoardStore.images.value && sessionOf(sid)?.images === true) {
    open.line = openImageLine(open);
    open.pasteKey = new PasteKey(() => pressKey(open, CTRL_V));
  }
  answerQueriesOnlyAsResponder(open);
  term.onRender(() => {
    if (open.cut) placeTerminal(open);
  });
  term.onResize(() => open.line?.interrupted());
  term.onData((text) => {
    const data = new TextEncoder().encode(text);
    if (open.pastingPath || isReport(text)) sendAside(open, data);
    else sendInput(open, data);
  });
  /* Only mouse reports come this way, which are no input to the prompt. */
  term.onBinary((text) =>
    sendAside(
      open,
      Uint8Array.from(text, (character) => character.charCodeAt(0) & 0xff),
    ),
  );
  rescaleTerminal(open);
  connectTerminal(open);
  return open;
}

/* Whether xterm.js gets the key. The chord that leaves the terminal comes here for every event
   type of the key; none of them may send anything to the program. */
function takesKey(open: OpenTerminal, event: KeyboardEvent): boolean {
  if (LayoutStore.sideBySide.value && PageLayout.leavesTerminal(event)) {
    if (event.type === "keydown") {
      event.preventDefault();
      leaveTerminal(open);
    }
    return false;
  }
  /* The browser pastes on a Ctrl+V that xterm.js does not see. */
  return !open.pasteKey?.withholds(event);
}

function followSize(
  term: Terminal,
  opened: () => OpenTerminal,
): TerminalSize.Follower {
  return new TerminalSize.Follower(
    {
      measure: () => fittingSize(opened()),
      current: () => ({ cols: term.cols, rows: term.rows }),
      send: (frame) => {
        if (!opened().connected) return false;
        sendTerminal(opened(), JSON.stringify(frame));
        return true;
      },
      mayHaveSettled: () => opened().line?.changed(),
    },
    { visible: !document.hidden, focused: document.hasFocus() },
  );
}

/* A size change made by someone else only rescales the terminal: it is not the page's own room
   changing, so it never reaches the follower. */
function followOutput(
  term: Terminal,
  opened: () => OpenTerminal,
): TerminalQueue {
  return new TerminalQueue(term, {
    output: () => opened().line?.changed(),
    size: () => {
      const open = opened();
      open.size.sizeApplied();
      rescaleTerminal(open);
      open.line?.changed();
    },
    reset: () => {
      const open = opened();
      open.size.resetApplied();
      open.line?.interrupted();
    },
    responder: (isResponder) => {
      const open = opened();
      open.responder = isResponder;
      open.size.responderApplied(isResponder);
      open.line?.changed();
    },
    fact: (fact) => opened().size.factApplied(fact),
  });
}

export function closeTerminal(): void {
  cutAdjustment();
  const open = TerminalStore.terminal.value;
  if (!open) return;
  TerminalStore.terminal.value = null;
  open.pasteKey?.cancel();
  closeImageLine(open);
  dropSocket(open);
  open.size.close();
  open.queue.close();
  clearTimeout(open.retryTimer);
  open.term.dispose();
  TerminalStore.terminalFocused.value = false;
  fillFrame(null);
  drawControl({ inputs: inputsNow() });
}

/* Has what the page holds of the terminal of session `from` go on under the id `to`: its size and
   focus, and the images that were not sent. */
export function handOverTerminal(from: string, to: string): void {
  if (TerminalStore.terminal.value?.sid === from)
    SelectionStore.handOver.value = from;
  const left = TerminalStore.imagesLeft.value;
  if (left?.sid === from) left.sid = to;
}

/* ---------- the connection ---------- */

function connectTerminal(open: OpenTerminal): void {
  if (open.ticketAsk) return;
  clearTimeout(open.retryTimer);
  open.retryTimer = 0;
  if (!mayConnect(open)) return;
  if (PairingStore.deviceToken() === null) openSocket(open, null);
  else askForTicket(open);
}

/* Whether a socket can be opened now; where it cannot, the page says how things stand. */
function mayConnect(open: OpenTerminal): boolean {
  const session = sessionOf(open.sid);
  if (!session || controlState(session) !== "live") {
    redraw();
    return false;
  }
  if (
    session.starting &&
    (startingOver(open.sid) || !startingListed(open.sid))
  ) {
    showState(open, terminalState(open));
    return false;
  }
  return true;
}

/* A browser can put no token on a WebSocket, so a paired one asks for a ticket before each. An ask
   that the terminal has dropped since opens nothing. */
function askForTicket(open: OpenTerminal): void {
  const ask = new AbortController();
  open.ticketAsk = ask;
  const limit = setTimeout(() => ask.abort(), SILENT_MS);
  showState(open, terminalState(open));
  terminalTicket(open.sid, ask.signal)
    .then(
      (ticket) => {
        if (open.ticketAsk !== ask) return;
        open.ticketAsk = null;
        if (mayConnect(open)) openSocket(open, ticket);
      },
      () => {
        if (open.ticketAsk === ask) retryTerminal(open);
      },
    )
    .finally(() => clearTimeout(limit));
}

function openSocket(open: OpenTerminal, ticket: string | null): void {
  const socket = new WebSocket(terminalUrl(open.sid, ticket));
  socket.binaryType = "arraybuffer";
  open.socket = socket;
  showState(open, terminalState(open));
  socket.onopen = () => {
    open.retries = 0;
    open.connected = true;
    open.size.connected();
    showState(open, terminalState(open));
    watchSilence(open);
  };
  socket.onmessage = (event: MessageEvent<string | ArrayBuffer>) => {
    watchSilence(open);
    if (typeof event.data === "string") takeFrame(open, event.data);
    else open.queue.output(new Uint8Array(event.data));
  };
  socket.onclose = () => retryTerminal(open);
}

function dropSocket(open: OpenTerminal): void {
  clearTimeout(open.silenceTimer);
  open.ticketAsk?.abort();
  open.ticketAsk = null;
  const socket = open.socket;
  open.socket = null;
  open.connected = false;
  open.responder = false;
  open.size.disconnected();
  open.queue.drop();
  open.line?.interrupted();
  if (!socket) return;
  socket.onopen = socket.onmessage = socket.onclose = null;
  socket.close();
}

function retryTerminal(open: OpenTerminal): void {
  dropSocket(open);
  open.retries++;
  showState(open, terminalState(open));
  if (startingOver(open.sid)) return;
  const delay = RETRY_S[Math.min(open.retries, RETRY_S.length) - 1] ?? 0;
  open.retryTimer = window.setTimeout(
    () => connectTerminal(open),
    delay * 1000,
  );
}

/* Without a frame for this long, not even the server's regular "alive", the connection is taken
   for dead. */
function watchSilence(open: OpenTerminal): void {
  clearTimeout(open.silenceTimer);
  open.silenceTimer = window.setTimeout(() => retryTerminal(open), SILENT_MS);
}

/* Coming back to the page or to the network retries at once rather than after the delay. */
export function wakeTerminal(): void {
  const open = TerminalStore.terminal.value;
  if (open && !open.socket && !document.hidden) connectTerminal(open);
}

type Frame = {
  type?: unknown;
  cols?: unknown;
  rows?: unknown;
  responder?: unknown;
  generation?: unknown;
  owner?: unknown;
  answered?: unknown;
  outcome?: unknown;
  exitCode?: unknown;
};

function readFrame(text: string): Frame | null {
  try {
    const frame: unknown = JSON.parse(text);
    return frame && typeof frame === "object" ? frame : null;
  } catch {
    return null;
  }
}

function oneOf<T extends string>(
  value: unknown,
  known: readonly T[],
): T | null {
  return known.find((one) => one === value) ?? null;
}

function sizeFactIn({
  generation,
  owner: ownerSent,
  cols,
  rows,
  answered,
  outcome: outcomeSent,
}: Frame): TerminalSize.SizeFact | null {
  const owner = oneOf(ownerSent, ["you", "page", "none"]);
  const outcome = oneOf(outcomeSent, ["applied", "refused", "notYet"]);
  if (!owner || !outcome) return null;
  if (typeof generation !== "number" || typeof answered !== "number")
    return null;
  if (typeof cols !== "number" || typeof rows !== "number") return null;
  return { generation, owner, cols, rows, answered, outcome };
}

function takeFrame(open: OpenTerminal, text: string): void {
  const frame = readFrame(text);
  if (!frame) return;
  const { type, cols, rows } = frame;
  if (type === "reset") open.queue.reset();
  else if (type === "size") {
    if (
      typeof cols === "number" &&
      typeof rows === "number" &&
      cols >= 1 &&
      rows >= 1
    )
      open.queue.size(cols, rows);
  } else if (type === "responder")
    open.queue.responder(frame.responder === true);
  else if (type === "sizeFact") {
    const fact = sizeFactIn(frame);
    if (fact) open.queue.fact(fact);
  } else if (type === "ended") {
    dropSocket(open);
    if (startingName(open.sid) !== null) {
      /* The terminal keeps its last screen, which may say why the program ended. */
      startingSessionEnded(open.sid, frame.exitCode);
      return;
    }
    TerminalStore.terminalEnded.value = open.sid;
    showState(open, { line: "Ended" });
    redraw();
  }
}

/* The terminal connection of the starting session `id`, as SessionStarting.decide takes it. The
   page opens none while the board does not list the session, so one that is neither open nor
   about to be opened is lost. */
export function terminalConnection(id: string): "open" | "connecting" | "lost" {
  const open = TerminalStore.terminal.value;
  if (!open || open.sid !== id) return "lost";
  if (open.connected) return "open";
  return open.retries < 2 && (open.socket || open.ticketAsk || open.retryTimer)
    ? "connecting"
    : "lost";
}

/* Connects the terminal of the starting session `id` again, if it is on screen without a
   connection and the board lists the session again. */
export function resumeTerminal(id: string): void {
  const open = TerminalStore.terminal.value;
  if (
    open?.sid === id &&
    !open.socket &&
    !open.retryTimer &&
    startingListed(id)
  )
    connectTerminal(open);
}

/* ---------- what is said of it ---------- */

/* `line` in the Control bar, and `brief`, where there is one, in its place in the bar above the
   page. */
type TerminalState = { line: string; brief?: string };

function terminalState(open: OpenTerminal): TerminalState {
  const over = startingOver(open.sid);
  if (over) return over;
  if (open.connected) return connectedState(open.sid);
  return {
    line: open.retries
      ? "Reconnecting… (attempt " + open.retries + ")"
      : "Connecting…",
  };
}

function connectedState(sid: string): TerminalState {
  const name = startingName(sid);
  return name === null
    ? { line: "Connected" }
    : {
        line:
          name +
          " has not registered yet; if it asks something, answer it here",
        brief: "not registered yet; answer it here",
      };
}

function stateMark(open: OpenTerminal): RowMark {
  if (open.connected) return CONTROL_MARKS.connected;
  if (TerminalStore.terminalEnded.value === open.sid || startingOver(open.sid))
    return CONTROL_MARKS.none;
  return open.retries ? CONTROL_MARKS.reconnecting : CONTROL_MARKS.connecting;
}

function showState(open: OpenTerminal, state: TerminalState): void {
  showControlState(state.line, stateMark(open));
  TerminalStore.stateBrief.value = state.brief || null;
  drawBar();
  drawControl({ inputs: inputsNow(open) });
}

/* Says anew how the terminal of session `id` is doing, if it is the open one. */
export function showTerminalState(id: string): void {
  const open = TerminalStore.terminal.value;
  if (open?.sid === id) showState(open, terminalState(open));
}

/* ---------- the focus and the size ---------- */

export function focusTerminal(): void {
  TerminalStore.terminal.value?.term.focus();
}

export function terminalGainedFocus(): void {
  TerminalStore.terminalFocused.value = true;
  showTerminalKeys();
}

export function terminalLostFocus(): void {
  TerminalStore.terminalFocused.value = false;
  TerminalStore.terminal.value?.pasteKey?.cancel();
  showTerminalKeys();
}

/* Tells the open terminal, if any, of a change of a column's width by the user, while which it
   asks for no size. */
export const terminalAdjustment = {
  started(): void {
    TerminalStore.terminal.value?.size.adjustmentStarted();
  },
  used(): void {
    TerminalStore.terminal.value?.size.used();
  },
  ended(widthChanged: boolean): void {
    TerminalStore.terminal.value?.size.adjustmentEnded(widthChanged);
  },
  /** The handle or the terminal goes. */
  cut(): void {
    TerminalStore.terminal.value?.size.adjustmentCut();
  },
};

export function tellPageFocused(focused: boolean): void {
  TerminalStore.terminal.value?.size.focused(focused);
}

export function tellPageVisible(visible: boolean): void {
  TerminalStore.terminal.value?.size.visible(visible);
}

/* A row drawn while the symbols font was still loading can keep the fallback glyph. */
export function drawTerminalAnew(): void {
  const term = TerminalStore.terminal.value?.term;
  term?.refresh(0, term.rows - 1);
}
