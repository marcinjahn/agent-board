import { readAddresses } from "./addresses.ts";
import "@xterm/xterm/css/xterm.css";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/layout.css";
import "./styles/components.css";

import xterm from "@xterm/xterm/lib/xterm.js";

import { TerminalQueue } from "./rules/terminal-queue.ts";
import * as TerminalSize from "./rules/terminal-size.ts";
import * as PageLayout from "./rules/page-layout.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import * as NotificationRules from "./rules/notification-rules.ts";
import * as ImageAttach from "./rules/image-attach.ts";
import { ICON_ATTRIBUTES, pathsOf } from "./drawings.ts";
import * as Marks from "./marks.ts";
import {
  controlLive,
  controlState,
  currentSession,
  displayedTitle,
  endStage,
  sessionOf,
  startingListed,
  startingOver,
} from "./sessions.ts";
import {
  barBottom,
  barHeight,
  closeSessionsPage,
  closeStartForm,
  cutAdjustment,
  cutStrandedAdjustment,
  drawBarTitle,
  drawHandleValues,
  drawParts,
  focusRailButton,
  hideStartForm,
  isInStartForm,
  measureBar,
  mountPage,
  placeStartForm,
  revealNewCurrentTab,
  setNote,
  showSessionMenu,
} from "./page.tsx";
import { showFragment } from "./address.ts";
import { cssValue } from "./css-values.ts";
import { barStands, writeCompactView } from "./frame.ts";
import {
  closeControlView,
  finePointer,
  followStoredWidth,
  readStoredWidths,
  readTerminalClosed,
  sizeColumns,
  updateLayout,
} from "./layout.ts";
import {
  followAddress,
  openTappedNotice,
  poll,
  refresh,
  startPolling,
} from "./board-reading.ts";
import { followKeys } from "./page-keys.ts";
import { registerPageScript } from "./page-script.ts";
import { followTime } from "./passing-time.ts";
import { followNotifications, openPush } from "./push.ts";
import {
  followStarting,
  rememberView,
  rememberedView,
  selectSession,
  startingSessionEnded,
} from "./selected-session.ts";
import { STARTING, sendForReply, sessionPath, startingName, terminalUrl } from "./server.ts";
import { focusCursor, followCursor, isInDecisions, rowsInSight } from "./cursor.ts";
import { readStoredFolds } from "./folds.ts";
import { searchInput } from "./components/items-frame.tsx";
import { keepPlace, scrollerOf } from "./place.ts";
import { followHolds, followRedraws, redraw, requestRedraw } from "./redraw.ts";
import * as BoardStore from "./stores/board.ts";
import * as DrawingStore from "./stores/drawing.ts";
import * as EndingStore from "./stores/ending.ts";
import * as ImageStore from "./stores/images.ts";
import { drop, put } from "./stores/keyed.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as NotificationStore from "./stores/notifications.ts";
import * as Remembered from "./stores/remembered.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as StartFormStore from "./stores/start-form.ts";
import * as TerminalStore from "./stores/terminal.ts";
import "./registered-views.ts";

/* First, because the code below looks up elements of the frame while it is evaluated. */
mountPage();
registerPageScript({
  goOnIn: goOnIn,
  sizeTerminalFont: sizeOpenTerminalFont,
  terminalColumns: terminalColumns,
  rescaleTerminalSoon: rescaleTerminalSoon,
  terminalAdjustment: {
    started: function () {
      if (TerminalStore.terminal.value) TerminalStore.terminal.value.size.adjustmentStarted();
    },
    used: function () {
      if (TerminalStore.terminal.value) TerminalStore.terminal.value.size.used();
    },
    ended: function (widthChanged) {
      if (TerminalStore.terminal.value)
        TerminalStore.terminal.value.size.adjustmentEnded(widthChanged);
    },
    cut: function () {
      if (TerminalStore.terminal.value) TerminalStore.terminal.value.size.adjustmentCut();
    },
  },
  openSession: openSession,
  focusTerminalClose: function () {
    $("terminal-close").focus({ preventScroll: true });
  },
  toggleEnded: toggleEnded,
  openStartingSession: openStartingSession,
  terminalConnection: startingConnection,
  resumeTerminal: resumeStartingTerminal,
  showTerminalState: function (id) {
    var t = TerminalStore.terminal.value;
    if (t && t.sid === id) showTerminalState(t, terminalState(t));
  },
  handOverTerminal: function (from, to) {
    if (TerminalStore.terminal.value && TerminalStore.terminal.value.sid === from)
      SelectionStore.handOver.value = from;
    if (TerminalStore.messageLeft.value && TerminalStore.messageLeft.value.sid === from)
      TerminalStore.messageLeft.value.sid = to;
  },
});

followRedraws({
  showParts: applyControlParts,
  showSideBySide: showSideBySide,
  show: function (session) {
    showControl(session);
    renderImageButton(session);
    renderEndControl(endControlSession());
  },
});

var Terminal = xterm.Terminal;

var END_CONFIRM_MS = 5000;
/* Longer than the board server's grace period and forced stage together. */
var STARTING_END_MS = 20000;
var TERMINAL_RETRY_S = [1, 2, 4, 8, 10];
var TERMINAL_SILENT_MS = 10000;
var TERMINAL_MIN_ROWS = 5;
var CONTROL_BOTTOM_GAP = 8;
var TERMINAL_TAP_SLOP = 10;
/* The names of xterm.js's theme; the token of `brightRed` is --term-bright-red. */
var TERMINAL_COLOURS = [
  "black",
  "red",
  "green",
  "yellow",
  "blue",
  "magenta",
  "cyan",
  "white",
  "brightBlack",
  "brightRed",
  "brightGreen",
  "brightYellow",
  "brightBlue",
  "brightMagenta",
  "brightCyan",
  "brightWhite",
];
var KEYS = [
  { label: "Esc", name: "Escape", key: "Escape", code: "Escape", keyCode: 27 },
  {
    label: "Shift-Tab",
    name: "Shift-Tab",
    key: "Tab",
    code: "Tab",
    keyCode: 9,
    shiftKey: true,
  },
  { label: "←", name: "Left arrow", key: "ArrowLeft", code: "ArrowLeft", keyCode: 37 },
  { label: "↑", name: "Up arrow", key: "ArrowUp", code: "ArrowUp", keyCode: 38 },
  { label: "↓", name: "Down arrow", key: "ArrowDown", code: "ArrowDown", keyCode: 40 },
  { label: "→", name: "Right arrow", key: "ArrowRight", code: "ArrowRight", keyCode: 39 },
  { label: "Enter", name: "Enter", key: "Enter", code: "Enter", keyCode: 13 },
  { label: "Ctrl-C", name: "Control-C", key: "c", code: "KeyC", keyCode: 67, ctrlKey: true },
];
var ENTER = KEYS.find(function (spec) {
  return spec.key === "Enter";
});
var CTRL_V = { key: "v", code: "KeyV", keyCode: 86, ctrlKey: true };

ImageStore.intake.value = new ImageAttach.ImageIntake(prepareImage);

function $(id) {
  return document.getElementById(id);
}

function h(tag, props) {
  var el = document.createElement(tag);
  var key;
  for (key in props || {}) {
    var v = props[key];
    if (v == null || v === false) continue;
    if (key === "class") el.className = v;
    else if (key === "text") el.textContent = v;
    else if (key.slice(0, 2) === "on") el.addEventListener(key.slice(2), v);
    else el.setAttribute(key, v === true ? "" : v);
  }
  append(el, [].slice.call(arguments, 2));
  return el;
}

/* Appends every argument after `el`: a node, a text, an array of them, or nothing. */
function append(el) {
  [].slice.call(arguments, 1).forEach(function (kid) {
    if (kid == null || kid === false) return;
    if (Array.isArray(kid))
      kid.forEach(function (k) {
        append(el, k);
      });
    else el.append(kid.nodeType ? kid : document.createTextNode(String(kid)));
  });
}

function str(v) {
  return NotificationRules.str(v);
}

var SVG = "http://www.w3.org/2000/svg";

/* The DOM form of an icon. */
function icon(name) {
  var svg = document.createElementNS(SVG, "svg");
  Object.entries(ICON_ATTRIBUTES).forEach(function (attribute) {
    svg.setAttribute(attribute[0], attribute[1]);
  });
  pathsOf(name).forEach(function (part) {
    var path = document.createElementNS(SVG, "path");
    path.setAttribute("d", part.d);
    if (part.className) path.setAttribute("class", part.className);
    svg.append(path);
  });
  return svg;
}

// What the link of an item is called: the name the session gave it, else
// the pull request or the site it leads to.
/* Without a view the one remembered for the session applies. */
function openSession(sid, view) {
  hideStartForm();
  if (view) rememberView(sid, view);
  var shown = view || rememberedView(sid);
  showFragment(sid, shown);
  selectSession(sid, shown);
  /* Another session or view leaves the session menu and a pending confirmation behind. */
  showSessionMenu(false);
  confirmEnd(null);
  redraw();
  closeSessionsPage();
}

function isTextField(el) {
  return (
    !!el &&
    (el.tagName === "TEXTAREA" || (el.tagName === "INPUT" && el.type === "text"))
  );
}

function toggleEnded() {
  SelectionStore.showEnded.value = !SelectionStore.showEnded.value;
  redraw();
}

function controlHint(state) {
  if (state === "unlinked")
    return "This session has not reported its terminal to the board yet, so it cannot be reached here.";
  if (state === "ended") return "This session has ended.";
  return null;
}

/* Side by side a Control view without a terminal keeps its bar, which says why; elsewhere the
   hint is all there is of it. */
function showControlHint(state) {
  var text = controlHint(state);
  var bar = !!text && LayoutStore.sideBySide.value;
  var hint = $("control-hint");
  writeText(hint, bar ? "" : text || "");
  hint.hidden = !text || bar;
  $("control-live").hidden = state !== "live" && !bar;
  if (bar) showControlState(text, CONTROL_MARKS.none);
}

/* The marks of what the Control bar says; `none` is for a session without a connection. */
var CONTROL_MARKS = {
  connected: { shape: "disc", tone: "ok" },
  connecting: { shape: "dotted", tone: "idle" },
  reconnecting: { shape: "ring", tone: "warn" },
  none: { shape: "dash", tone: "idle" },
};

/* The mark is replaced only when it changes. */
function showControlState(text, mark) {
  TerminalStore.stateLine.value = text;
  writeText($("control-state"), text);
  var box = $("control-mark");
  var name = Marks.markClass(mark);
  if (box.className === name) return;
  box.className = name;
  box.replaceChildren(icon(mark.shape));
}

/* The one place the Control view is told which session it shows and in what state. While
   both stay the same a refresh leaves what is inside untouched. */
function showControl(session) {
  $("control").hidden = !session;
  var sid = session ? session.id : null;
  var state = session ? controlState(session) : null;
  showControlHint(state);
  if (sid === TerminalStore.controlSid.value && state === TerminalStore.controlState.value) return;
  showSessionMenu(false);
  /* Read before the old terminal is removed, which takes the focus with it. */
  var takeOver = SessionFollow.terminalSwitch({
    state: state,
    from: SelectionStore.handOver.value,
    shown: TerminalStore.controlSid.value,
    focusInTerminal: $("terminal-frame").contains(document.activeElement),
  });
  SelectionStore.handOver.value = null;
  var shownBefore = TerminalStore.controlSid.value;
  var message = TerminalStore.messageLeft.value;
  TerminalStore.controlSid.value = sid;
  TerminalStore.controlState.value = state;
  closeTerminal(takeOver.keepSize);
  /* The session menu shows this line also with no Control view. */
  if (!sid) showControlState("", CONTROL_MARKS.none);
  if (!takeOver.keepMessage) {
    TerminalStore.messageLeft.value = sid ? null : messageLeftBehind(shownBefore);
    emptyMessageBox();
    dropPendingImages();
    /* Before the terminal opens, which takes its size from the room this leaves. */
    if (state === "live" && message && message.sid === sid) putMessageBack(message);
  }
  if (state === "live") TerminalStore.terminal.value = openTerminal(sid);
  showTerminalKeys();
  if (TerminalStore.terminal.value && takeOver.focus) TerminalStore.terminal.value.term.focus();
}

function messageLeftBehind(sid) {
  var text = $("message-text").value;
  var images = ImageStore.pending.value.list();
  return text || images.length
    ? { sid: sid, text: text, images: images }
    : TerminalStore.messageLeft.value;
}

function putMessageBack(message) {
  $("message-text").value = message.text;
  ImageStore.pending.value.putBack(message.images);
  renderPendingImages();
  var failed = ImageStore.pending.value.list().filter(function (entry) {
    return entry.state === "failed";
  })[0];
  if (failed) showImageStatus(failed.reason);
  growMessageBox();
}

/* ---------- parts around the terminal ---------- */

/* Shows and hides what surrounds the terminal as PageLayout.controlParts says, which
   LayoutStore.parts keeps and by which the header is drawn. It measures nothing. */
function applyControlParts(parts) {
  var live = controlLive();
  $("terminal-frame").hidden = !parts.frame || !live;
  $("message-box").hidden = !parts.messageBox || !live;
  $("key-row").hidden = !parts.keyRow;
}

/* ---------- the views side by side ---------- */

function goOnIn(view) {
  rememberView(SelectionStore.sid.value, view);
  showFragment(SelectionStore.sid.value, view);
  SelectionStore.view.value = view;
}

/* Says whether the layout or the widths of the columns changed. */
function showSideBySide(on) {
  var changed = on !== LayoutStore.sideBySide.value;
  LayoutStore.sideBySide.value = on;
  cutStrandedAdjustment();
  $("terminal-close").hidden = !on;
  if (changed) showTerminalKeys();
  var resized = sizeColumns();
  return changed || resized;
}

/* Side by side, the keyboard goes to the terminal only after the `i` key or a click, and the
   terminal is not a stop of Tab; the hint in the Control bar says which way the focus goes
   next. */
function showTerminalKeys() {
  var input = TerminalStore.terminal.value && TerminalStore.terminal.value.term.textarea;
  if (input) {
    if (LayoutStore.sideBySide.value) input.tabIndex = -1;
    else input.removeAttribute("tabindex");
  }
  var keys = $("control-keys");
  var named = LayoutStore.sideBySide.value && !!TerminalStore.terminal.value;
  keys.hidden = !named;
  keys.replaceChildren();
  if (named)
    keys.append(
      TerminalStore.terminalFocused.value
        ? keyHint(["Alt", "`"], "back to Decisions")
        : keyHint(["i"], "or click to type here"),
    );
}

/* The chord that leaves the terminal puts the focus on the Decisions half. */
function leaveTerminal(t) {
  if (rowsInSight().length) focusCursor();
  else t.term.blur();
}

/* ---------- End session control ---------- */

function endReason(session) {
  if (EndingStore.endError.value && EndingStore.endError.value.sid === session.id)
    return EndingStore.endError.value.reason;
  var ending = session.ending;
  return ending && ending.state === "failed"
    ? "Could not end this session: " + str(ending.reason)
    : "";
}

function controlSession() {
  return TerminalStore.controlSid.value ? sessionOf(TerminalStore.controlSid.value) : null;
}

/* The session whose End session control the page offers: under the bar the one on screen,
   whose menu is there in either view; otherwise that of the Control view. */
function endControlSession() {
  if (!barStands()) return controlSession();
  return controlLive() ? currentSession() : null;
}

/* The confirmation falls back by itself, so a tap meant for another moment cannot end a
   session. */
function confirmEnd(sid) {
  clearTimeout(EndingStore.endConfirmTimer.value);
  EndingStore.endConfirm.value = sid;
  if (!sid) return;
  EndingStore.endConfirmTimer.value = setTimeout(function () {
    if (EndingStore.endConfirm.value !== sid) return;
    EndingStore.endConfirm.value = null;
    renderEndControl(endControlSession());
  }, END_CONFIRM_MS);
}

function endSession(sid) {
  var starting = startingName(sid) !== null;
  var accepted = false;
  confirmEnd(null);
  EndingStore.endError.value = null;
  put(EndingStore.endRequests, sid, {});
  renderEndControl(endControlSession());
  requestRedraw();
  sendForReply(sessionPath(sid) + "/ending", {})
    .then(
      function (reply) {
        accepted = reply.ok;
        var error = str(reply.body && reply.body.error);
        var refused = reply.status === 409 ? error : "";
        var ended = refused === "this session has ended";
        var uncontrollable = refused === "this session is not controllable";
        /* No longer a starting session: the refreshed board shows what became of it. */
        var gone = starting && reply.status === 404;
        if (ended) TerminalStore.terminalEnded.value = sid;
        else if (!reply.ok && !uncontrollable && !gone)
          EndingStore.endError.value = {
            sid: sid,
            reason: "Could not end this session: " + (error || "HTTP " + reply.status),
          };
        /* A refresh that fails is for the poll to report. */
        return refresh().catch(function () {});
      },
      function () {
        EndingStore.endError.value = {
          sid: sid,
          reason: "Could not reach the board. Try again.",
        };
      },
    )
    .then(function () {
      if (starting && accepted) awaitStartingEnd(sid);
      else drop(EndingStore.endRequests, sid);
      requestRedraw();
    });
}

/* The board says nothing about the ending of a starting session: the session leaves the board
   once it has ended, and stays listed when the ending failed. */
function awaitStartingEnd(sid) {
  var request = EndingStore.endRequests.value[sid];
  if (!request) return;
  setTimeout(function () {
    if (EndingStore.endRequests.value[sid] !== request) return;
    drop(EndingStore.endRequests, sid);
    if (TerminalStore.controlSid.value === sid)
      EndingStore.endError.value = {
        sid: sid,
        reason: "Could not end this session: it is still running",
      };
    requestRedraw();
  }, STARTING_END_MS);
}

function endControlParts(session, stage, reason) {
  var sid = session.id;
  if (stage === "ending")
    return h("span", { class: "end-status", role: "status", text: "Ending…" });
  var reasonLine = reason
    ? h("span", { class: "end-reason", role: "status", text: reason })
    : null;
  if (stage === "confirming")
    return [
      reasonLine,
      h("button", {
        type: "button",
        class: "btn quiet danger",
        id: "end-confirm",
        text: "End " + displayedTitle(session) + "?",
        onclick: function () {
          endSession(sid);
        },
      }),
      h("button", {
        type: "button",
        class: "btn quiet",
        id: "end-cancel",
        text: "Cancel",
        onclick: function () {
          confirmEnd(null);
          renderEndControl(endControlSession());
        },
      }),
    ];
  return [
    reasonLine,
    h("button", {
      type: "button",
      class: "btn",
      id: "end-session",
      text: "End session",
      onclick: function () {
        confirmEnd(sid);
        renderEndControl(endControlSession());
      },
    }),
  ];
}

/* Rebuilds the control only when what it shows changes, so the poll never replaces a
   button under a finger. It belongs to a live session. */
function renderEndControl(session) {
  var live = session && controlState(session) === "live" && !startingOver(session.id);
  var shown = live ? session : null;
  var sid = shown ? shown.id : null;
  if (EndingStore.endConfirm.value !== sid) confirmEnd(null);
  if (EndingStore.endError.value && EndingStore.endError.value.sid !== sid)
    EndingStore.endError.value = null;
  var stage = shown ? endStage(shown) : "idle";
  if (stage === "ending") EndingStore.endError.value = null;
  var reason = shown && stage !== "ending" ? endReason(shown) : "";
  var title = shown ? displayedTitle(shown) : "";
  var key = JSON.stringify([sid, stage, title, reason]);
  if (key === DrawingStore.endShown.value) return;
  DrawingStore.endShown.value = key;
  var actions = $("control-actions");
  var focused = actions.contains(document.activeElement);
  actions.replaceChildren();
  if (shown) append(actions, endControlParts(shown, stage, reason));
  DrawingStore.endingShown.value = stage === "ending";
  enableControlInputs(!!TerminalStore.terminal.value && TerminalStore.terminal.value.connected);
  var first = actions.querySelector("button");
  if (focused && first) first.focus({ preventScroll: true });
  rescaleTerminalSoon();
}

/* ---------- terminal ---------- */

/* The terminal of the open Control view, with its WebSocket to the session's terminal. It
   reconnects until the view closes or the session ends. */
function openTerminal(sid) {
  var scaled = h("div", { class: "terminal-scaled" });
  $("terminal-frame").replaceChildren(scaled);
  var t = {
    sid: sid,
    term: new Terminal({
      vtExtensions: { kittyKeyboard: true },
      scrollback: 5000,
      fontFamily: cssValue("--terminal-font"),
      theme: terminalTheme(),
      cursorBlink: false,
    }),
    scaled: scaled,
    scale: 1,
    frameRoom: Infinity, // the height the frame must not exceed
    cut: false, // whether the frame is lower than the terminal
    socket: null,
    connected: false,
    responder: false,
    retries: 0,
    retryTimer: 0,
    silenceTimer: 0,
    queue: null,
    size: null,
    line: null, // the ImageAttach.ImageLine of a session that takes images
    pasteKey: null, // the ImageAttach.PasteKey of such a session
    pastingPath: false, // the line's own paste is on its way through the emulator
  };
  sizeTerminalFont(t.term);
  t.term.open(scaled);
  /* The chord that leaves the terminal reaches xterm.js for every event type of the key; none of
     them may send anything to the program. */
  t.term.attachCustomKeyEventHandler(function (e) {
    if (LayoutStore.sideBySide.value && PageLayout.leavesTerminal(e)) {
      if (e.type === "keydown") {
        e.preventDefault();
        leaveTerminal(t);
      }
      return false;
    }
    /* The browser pastes on a Ctrl+V that xterm.js does not see. */
    return !t.pasteKey || !t.pasteKey.withholds(e);
  });
  t.size = new TerminalSize.Follower(
    {
      measure: function () {
        return fittingSize(t);
      },
      current: function () {
        return { cols: t.term.cols, rows: t.term.rows };
      },
      send: function (frame) {
        if (!t.connected) return false;
        sendTerminal(t, JSON.stringify(frame));
        return true;
      },
      mayHaveSettled: function () {
        if (t.line) t.line.changed();
      },
    },
    { visible: !document.hidden, focused: document.hasFocus() },
  );
  /* A size change made by someone else only rescales the terminal: it is not the page's own
     room changing, so it never reaches the follower. */
  t.queue = new TerminalQueue(t.term, {
    output: function () {
      if (t.line) t.line.changed();
    },
    size: function () {
      t.size.sizeApplied();
      rescaleTerminal(t);
      if (t.line) t.line.changed();
    },
    reset: function () {
      t.size.resetApplied();
      if (t.line) t.line.interrupted();
    },
    responder: function (isResponder) {
      t.responder = isResponder;
      t.size.responderApplied(isResponder);
      if (t.line) t.line.changed();
    },
  });
  var session = sessionOf(sid);
  if (BoardStore.images.value && session && session.images === true) {
    t.line = openImageLine(t);
    t.pasteKey = new ImageAttach.PasteKey(function () {
      pressKey(t, CTRL_V);
    });
  }
  answerQueriesOnlyAsResponder(t);
  t.term.onRender(function () {
    if (t.cut) placeTerminal(t);
  });
  t.term.onResize(function () {
    if (t.line) t.line.interrupted();
  });
  t.term.onData(function (text) {
    var data = new TextEncoder().encode(text);
    if (t.pastingPath || ImageAttach.isReport(text)) sendTerminal(t, data);
    else sendInput(t, data);
  });
  /* Only mouse reports come this way, which are no input to the prompt. */
  t.term.onBinary(function (text) {
    sendTerminal(
      t,
      Uint8Array.from(text, function (c) {
        return c.charCodeAt(0) & 0xff;
      }),
    );
  });
  rescaleTerminal(t);
  connectTerminal(t);
  return t;
}

function closeTerminal(keepSize) {
  cutAdjustment();
  var t = TerminalStore.terminal.value;
  if (!t) return;
  TerminalStore.terminal.value = null;
  if (t.pasteKey) t.pasteKey.cancel();
  closeImageLine(t);
  /* The same session host is behind the new sid, and its new connection takes the size within
     the host's wait for a new owner: dropped first, the socket gives nothing back. */
  if (keepSize) dropTerminalSocket(t);
  /* While the socket is still open, so the session size goes back before the connection closes. */
  t.size.close();
  t.queue.close();
  clearTimeout(t.retryTimer);
  if (!keepSize) dropTerminalSocket(t);
  t.term.dispose();
  TerminalStore.terminalFocused.value = false;
  $("terminal-frame").replaceChildren();
  $("terminal-frame").style.height = "";
  enableControlInputs(false);
}

var characters = document.createElement("canvas").getContext("2d");

/* The unrounded width of one terminal cell. xterm.js sizes its cells from this measurement, so
   the width of a character does not depend on how many columns the terminal has, as
   screen.offsetWidth / cols does after rounding. */
function cellWidth(fontSize, fontFamily) {
  characters.font = fontSize + "px " + fontFamily;
  return characters.measureText("W").width;
}

function terminalFontSize() {
  return parseFloat(cssValue("--term-size"));
}

/* xterm.js takes the line height as a multiple of the font's height, which it rounds up to
   whole device pixels, and rounds the product down to them. */
function terminalLineHeight(fontSize, fontFamily) {
  characters.font = fontSize + "px " + fontFamily;
  var metrics = characters.measureText("W");
  var font = Math.ceil(
    (metrics.fontBoundingBoxAscent + metrics.fontBoundingBoxDescent) * devicePixelRatio,
  );
  var line = Math.round(parseFloat(cssValue("--term-leading")) * devicePixelRatio);
  /* The half pixel keeps the rounding down from losing a whole one; 1 is the least allowed. */
  return font ? Math.max(1, (line + 0.5) / font) : 1;
}

function sizeTerminalFont(term) {
  var size = terminalFontSize();
  term.options.fontSize = size;
  term.options.lineHeight = terminalLineHeight(size, term.options.fontFamily);
}

/* The size differs between the window sizes, and the line height follows the zoom. */
function sizeOpenTerminalFont() {
  var frame = getComputedStyle($("terminal-frame"));
  if (TerminalStore.terminal.value) sizeTerminalFont(TerminalStore.terminal.value.term);
  return {
    frameSides:
      parseFloat(frame.borderLeftWidth) +
      parseFloat(frame.borderRightWidth) +
      2 * parseFloat(cssValue("--term-inset")),
    cellWidth: cellWidth(terminalFontSize(), cssValue("--terminal-font")),
  };
}

function terminalColumns() {
  var size = TerminalStore.terminal.value ? fittingSize(TerminalStore.terminal.value) : null;
  return size ? size.cols : null;
}

function terminalTheme() {
  var theme = {
    background: cssValue("--term-bg"),
    foreground: cssValue("--term-fg"),
    cursor: cssValue("--term-fg"),
    cursorAccent: cssValue("--term-bg"),
    selectionBackground: cssValue("--term-selection"),
  };
  TERMINAL_COLOURS.forEach(function (name) {
    var token = name.replace(/[A-Z]/, function (letter) {
      return "-" + letter.toLowerCase();
    });
    theme[name] = cssValue("--term-" + token);
  });
  return theme;
}

function paintTerminal() {
  if (TerminalStore.terminal.value)
    TerminalStore.terminal.value.term.options.theme = terminalTheme();
}

function connectTerminal(t) {
  clearTimeout(t.retryTimer);
  t.retryTimer = 0;
  var session = sessionOf(t.sid);
  if (!session || controlState(session) !== "live") {
    redraw();
    return;
  }
  if (session.starting && (startingOver(t.sid) || !startingListed(t.sid))) {
    showTerminalState(t, terminalState(t));
    return;
  }
  var socket = new WebSocket(terminalUrl(t.sid));
  socket.binaryType = "arraybuffer";
  t.socket = socket;
  showTerminalState(t, terminalState(t));
  socket.onopen = function () {
    t.retries = 0;
    t.connected = true;
    t.size.connected();
    showTerminalState(t, terminalState(t));
    watchTerminalSilence(t);
  };
  socket.onmessage = function (e) {
    watchTerminalSilence(t);
    if (typeof e.data === "string") terminalMessage(t, e.data);
    else t.queue.output(new Uint8Array(e.data));
  };
  socket.onclose = function () {
    retryTerminal(t);
  };
}

/* What is said of the terminal: `line` in the Control bar, and `brief`, where there is one, in
   its place in the bar above the page. */
function terminalState(t) {
  var over = startingOver(t.sid);
  if (over) return over;
  if (t.connected) return connectedState(t.sid);
  return { line: t.retries ? "Reconnecting… (attempt " + t.retries + ")" : "Connecting…" };
}

/* The terminal connection of the starting session `id`, as SessionStarting.decide takes it. The
   page opens none while the board does not list the session, so one that is neither open nor
   about to be opened is lost. */
function startingConnection(id) {
  var t = TerminalStore.terminal.value;
  if (!t || t.sid !== id) return "lost";
  if (t.connected) return "open";
  return t.retries < 2 && (t.socket || t.retryTimer) ? "connecting" : "lost";
}

/* Connects the terminal again once the board lists its starting session again. */
function resumeStartingTerminal(id) {
  var t = TerminalStore.terminal.value;
  if (t && t.sid === id && !t.socket && !t.retryTimer && startingListed(id)) connectTerminal(t);
}

function connectedState(sid) {
  var name = startingName(sid);
  return name === null
    ? { line: "Connected" }
    : {
        line: name + " has not registered yet; if it asks something, answer it here",
        brief: "not registered yet; answer it here",
      };
}

function dropTerminalSocket(t) {
  clearTimeout(t.silenceTimer);
  var socket = t.socket;
  t.socket = null;
  t.connected = false;
  t.responder = false;
  t.size.disconnected();
  t.queue.drop();
  if (t.line) t.line.interrupted();
  if (!socket) return;
  socket.onopen = socket.onmessage = socket.onclose = null;
  socket.close();
}

function retryTerminal(t) {
  dropTerminalSocket(t);
  t.retries++;
  showTerminalState(t, terminalState(t));
  if (startingOver(t.sid)) return;
  var delay = TERMINAL_RETRY_S[Math.min(t.retries, TERMINAL_RETRY_S.length) - 1];
  t.retryTimer = setTimeout(function () {
    connectTerminal(t);
  }, delay * 1000);
}

/* Without a frame for this long, not even the server's regular "alive", the connection is
   taken for dead. */
function watchTerminalSilence(t) {
  clearTimeout(t.silenceTimer);
  t.silenceTimer = setTimeout(function () {
    retryTerminal(t);
  }, TERMINAL_SILENT_MS);
}

/* Coming back to the page or to the network retries at once rather than after the delay. */
function wakeTerminal() {
  var t = TerminalStore.terminal.value;
  if (t && !t.socket && !document.hidden) connectTerminal(t);
}

function controlMark(t) {
  if (t.connected) return CONTROL_MARKS.connected;
  if (TerminalStore.terminalEnded.value === t.sid || startingOver(t.sid)) return CONTROL_MARKS.none;
  return t.retries ? CONTROL_MARKS.reconnecting : CONTROL_MARKS.connecting;
}

function showTerminalState(t, state) {
  showControlState(state.line, controlMark(t));
  TerminalStore.stateBrief.value = state.brief || null;
  drawBarTitle();
  enableControlInputs(t.connected);
}

/* The message box keeps its text while not connected; only what sends is disabled. */
function enableControlInputs(connected) {
  var sends = connected && !DrawingStore.endingShown.value;
  $("message-text").disabled = DrawingStore.endingShown.value;
  $("message-text").readOnly = ImageStore.sending.value;
  $("message-send").disabled =
    !sends || ImageStore.sending.value || ImageStore.intake.value.isBusy();
  $("key-row").querySelectorAll("button").forEach(function (button) {
    button.disabled = !sends;
  });
  $("image-add").disabled = !sends || ImageStore.sending.value;
  $("pending-images").querySelectorAll("button").forEach(function (button) {
    button.disabled = ImageStore.sending.value;
  });
}

/* ---------- message box and key row ---------- */

/* One line, unless LayoutStore.parts lets it grow: while it has the focus or holds text, or with
   the focus only. In the compact view it grows only as far as the terminal keeps its fewest rows.
   While images go into the prompt it keeps its height, as the row of pending images does, unless
   the viewport changes: a changed room resizes the session, and the line then reads its screen
   anew. */
function sizeMessageBox() {
  if (ImageStore.pendingHeld.value && placedInThisViewport()) {
    placePendingImages();
    return;
  }
  var field = $("message-text");
  var shown = field.style.height;
  /* One line, which is where the row of pending images is placed from. */
  field.style.height = "";
  var placement = pendingPlacement();
  /* As it was on screen: showPendingRow() may measure the page before it changes anything. */
  field.style.height = shown;
  showPendingRow(placement, fitMessageText);
}

function fitMessageText() {
  var field = $("message-text");
  var grows = LayoutStore.parts.value.messageGrows;
  var focused = document.activeElement === field;
  field.style.height = "";
  if (focused || (grows === "focus-or-text" && field.value !== "")) {
    field.style.height = "auto";
    var borders = field.offsetHeight - field.clientHeight;
    var wanted = field.scrollHeight + borders;
    field.style.height = (LayoutStore.compact.value ? compactMessageHeight(wanted) : wanted) + "px";
    if (LayoutStore.compact.value && focused) revealCaret(field);
  }
}

/* A browser scrolls a field to its caret at a key typed, but not when the field gets lower or
   narrower. A copy holding the text as far as the end of the caret's word ends with the caret's
   line. */
function revealCaret(field) {
  if (field.scrollHeight <= field.clientHeight) return;
  var caret = field.selectionEnd;
  var copy = h("textarea", { class: "field", rows: "1", "aria-hidden": "true" });
  Object.assign(copy.style, {
    position: "absolute",
    visibility: "hidden",
    overflow: "hidden",
    width: field.clientWidth + 2 * field.clientLeft + "px",
    height: "0",
    minHeight: "0",
  });
  copy.value = field.value.slice(0, caret) + /^\S*/.exec(field.value.slice(caret))[0];
  field.after(copy);
  var style = getComputedStyle(copy);
  var bottom = copy.scrollHeight;
  var top = bottom - parseFloat(style.paddingBottom) - parseFloat(style.lineHeight);
  copy.remove();
  field.scrollTop = Math.max(Math.min(field.scrollTop, top), bottom - field.clientHeight);
}

/* Called while the field's height is auto, which is one line: the room and the message box are
   then measured in one state, and with the inputs at their lowest. */
function compactMessageHeight(wanted) {
  var t = TerminalStore.terminal.value;
  var room = t && terminalRoom();
  var rows = room && TerminalSize.leastHeight(room, terminalCell(t));
  if (!rows) return wanted;
  return PageLayout.messageBoxHeight({
    wanted: wanted,
    line: $("message-text").offsetHeight,
    taken: $("message-box").getBoundingClientRect().height,
    room: room.height,
    rows: rows,
  });
}

function growMessageBox() {
  sizeMessageBox();
  rescaleTerminalSoon();
}

function emptyMessageBox() {
  var field = $("message-text");
  field.value = "";
  field.style.height = "";
}

/* The shown terminal, if the message box can be sent to it now. */
function sendableTerminal() {
  var t = TerminalStore.terminal.value;
  var busy = ImageStore.sending.value || ImageStore.intake.value.isBusy();
  return t && t.connected && !busy ? t : null;
}

function sendMessage() {
  var t = sendableTerminal();
  var text = $("message-text").value;
  if (!t) return;
  var images = t.line ? ImageStore.pending.value.list() : [];
  if (text === "" && !images.length) return;
  clearFinishedStatus();
  if (images.length && ImageStore.pending.value.warnBeforeSend()) {
    showImageStatus(
      text === ""
        ? ImageAttach.SENTENCES.mayBeInPromptNoText
        : ImageAttach.SENTENCES.mayBeInPrompt,
    );
    return;
  }
  deliverMessage(t, images, text);
}

function sendTextAlone() {
  var t = sendableTerminal();
  var text = $("message-text").value;
  if (!t || text === "") return;
  clearFinishedStatus();
  deliverMessage(t, [], text);
}

/* Sends at once, or through the line behind the images and whatever the line still does. */
function deliverMessage(t, images, text) {
  if (images.length || (t.line && t.line.isBusy())) {
    beginSend();
    t.line.send(images, text);
    return;
  }
  sendText(t, text);
  $("message-text").value = "";
  growMessageBox();
}

function beginSend() {
  ImageStore.sending.value = true;
  holdPendingImages(true);
  enableControlInputs(true);
}

/* Takes up again the Send of `text` and the images of `entries`, if the page still holds just
   them. */
function resumeSend(t, entries, text) {
  var pending = ImageStore.pending.value.list();
  var unchanged =
    sendableTerminal() === t &&
    $("message-text").value === text &&
    pending.length === entries.length &&
    pending.every(function (entry, at) {
      return entry.id === entries[at].id;
    });
  if (!unchanged) return false;
  clearFinishedStatus();
  beginSend();
  return true;
}

function sendText(t, text) {
  sendInput(t, JSON.stringify({ type: "message", text: text }));
}

/* xterm.js's legacy key encoder reads keyCode and which, which the KeyboardEvent constructor
   ignores. */
function pressKey(t, spec) {
  var event = new KeyboardEvent("keydown", {
    key: spec.key,
    code: spec.code,
    shiftKey: spec.shiftKey === true,
    ctrlKey: spec.ctrlKey === true,
    bubbles: true,
    cancelable: true,
  });
  Object.defineProperty(event, "keyCode", { value: spec.keyCode });
  Object.defineProperty(event, "which", { value: spec.keyCode });
  t.term.textarea.dispatchEvent(event);
}

/* Pressing these buttons must not move the focus, or the on-screen keyboard would open or
   close with them. */
function keepFocus(e) {
  e.preventDefault();
}

function buildMessageBox() {
  $("message-box").append(
    h("textarea", {
      id: "message-text",
      class: "field",
      rows: "1",
      placeholder: "Message to the session",
      "aria-label": "Message to the session",
      oninput: function (e) {
        if (e.target.value === "") withdrawTextAlone();
        growMessageBox();
      },
      onfocus: growMessageBox,
      onblur: growMessageBox,
      onkeydown: function (e) {
        if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && !e.isComposing) {
          e.preventDefault();
          sendMessage();
        }
      },
    }),
    h("button", {
      type: "button",
      class: "btn primary",
      id: "message-send",
      title: "Send (Ctrl+Enter)",
      disabled: true,
      text: "Send",
      onpointerdown: keepFocus,
      onclick: sendMessage,
    }),
  );
}

function buildKeyRow() {
  append(
    $("key-row"),
    KEYS.map(function (spec) {
      return h("button", {
        type: "button",
        class: "btn",
        "aria-label": spec.name,
        disabled: true,
        text: spec.label,
        onpointerdown: keepFocus,
        onclick: function () {
          if (TerminalStore.terminal.value && TerminalStore.terminal.value.connected)
            pressKey(TerminalStore.terminal.value, spec);
        },
      });
    }),
  );
}

function sendTerminal(t, data) {
  if (t.connected) t.socket.send(data);
}

/* For everything that can change the session's prompt, except the path of an image. */
function sendInput(t, data) {
  sendTerminal(t, data);
  if (t.line) t.line.wrote();
}

/* ---------- images ---------- */

function buildImageControls() {
  var field = h("input", {
    type: "file",
    id: "image-field",
    multiple: true,
    hidden: true,
    onchange: function () {
      if (!ImageStore.pickerStale.value) giveImages("button", Array.from(field.files));
      field.value = "";
    },
  });
  $("message-box").insertBefore(
    h(
      "button",
      {
        type: "button",
        class: "btn",
        id: "image-add",
        "aria-label": "Add images",
        title: "Add images",
        disabled: true,
        hidden: true,
        onpointerdown: keepFocus,
        onclick: function () {
          ImageStore.pickerStale.value = false;
          field.click();
        },
      },
      icon("image"),
    ),
    $("message-text"),
  );
  $("control-live").append(field);
  $("image-status").append(
    h("span", { class: "mark ok", hidden: true }, icon("disc")),
    h("span", { class: "image-status-text", onpointerdown: keepFocus }),
    h("button", {
      type: "button",
      class: "btn quiet image-status-alone",
      hidden: true,
      text: "Send the text alone",
      onpointerdown: keepFocus,
      onclick: sendTextAlone,
    }),
    h(
      "button",
      {
        type: "button",
        class: "btn quiet image-status-close",
        "aria-label": "Close",
        hidden: true,
        onpointerdown: keepFocus,
        onclick: clearFinishedStatus,
      },
      icon("close"),
    ),
  );
}

/* The button is there only for a session that takes images. */
function renderImageButton(session) {
  $("image-add").hidden = !BoardStore.images.value || !session || session.images !== true;
  $("image-field").accept = BoardStore.images.value ? BoardStore.images.value.types.join(",") : "";
}

/* The line in which images and the message sent with them go into the prompt of `t`. */
function openImageLine(t) {
  return new ImageAttach.ImageLine(
    {
      readiness: function () {
        if (!t.connected) return "disconnected";
        if (!t.queue.isIdle() || !t.size.isSettled()) return "wait";
        return t.term.modes.bracketedPasteMode ? "ready" : "noPaste";
      },
      read: function () {
        return ImageAttach.readPrompt(t.term.buffer.active);
      },
      upload: function (entry, done) {
        ImageStore.pending.value.sending(entry.id);
        renderPendingImages();
        return uploadImage(t.sid, entry.image, done);
      },
      paste: function (path) {
        t.pastingPath = true;
        try {
          t.term.paste(path);
        } finally {
          t.pastingPath = false;
        }
      },
      /* Not sendInput(): neither changes the prompt. */
      hold: function () {
        sendTerminal(t, JSON.stringify({ type: "holdPrompt" }));
      },
      release: function () {
        sendTerminal(t, JSON.stringify({ type: "releasePrompt" }));
      },
      sendMessage: function (text) {
        sendText(t, text);
      },
      pressEnter: function () {
        pressKey(t, ENTER);
      },
      taken: function (entry) {
        var removed = ImageStore.pending.value.remove(entry.id);
        renderPendingImages();
        return removed;
      },
      kept: function (entries, reason) {
        ImageStore.pending.value.keep(entries, reason);
        renderPendingImages();
      },
      resume: function (entries, text) {
        return resumeSend(t, entries, text);
      },
      status: showImageStatus,
      ended: function (sent) {
        ImageStore.sending.value = false;
        enableControlInputs(t.connected);
        /* Read-only since the Send began, so it holds just what was sent. */
        if (sent) $("message-text").value = "";
      },
      idle: function () {
        holdPendingImages(false);
      },
    },
    {
      now: function () {
        return performance.now();
      },
      setTimeout: function (callback, ms) {
        return setTimeout(callback, ms);
      },
      clearTimeout: function (timer) {
        clearTimeout(timer);
      },
    },
  );
}

/* The images on their way become pending ones, which showControl() then keeps for the session or
   drops. */
function closeImageLine(t) {
  if (!t.line) return;
  var dropped = t.line.drop();
  ImageStore.pending.value.keep(dropped.images, dropped.reason);
  t.line = null;
  ImageStore.sending.value = false;
  if (ImageStore.statusUnderWay.value) showImageStatus(null);
  renderPendingImages();
  holdPendingImages(false);
}

/* Calls `done(refusal)` or `done(null, path)`, unless the function it returns has been called
   first, which cancels the upload. */
function uploadImage(sid, image, done) {
  var reader = new FileReader();
  var cancelled = new AbortController();
  function answer(refusal, path) {
    if (!cancelled.signal.aborted) done(refusal, path);
  }
  reader.onerror = function () {
    answer(ImageAttach.SENTENCES.unreadable);
  };
  reader.onload = function () {
    var data = reader.result.slice(reader.result.indexOf(",") + 1);
    sendForReply(sessionPath(sid) + "/images", { data: data }, cancelled.signal).then(
      function (reply) {
        var path = reply.ok && str(reply.body && reply.body.path);
        if (path) answer(null, path);
        else answer(str(reply.body && reply.body.error) || "HTTP " + reply.status);
      },
      function () {
        answer("Could not reach the board. Try again.");
      },
    );
  };
  reader.readAsDataURL(image);
  return function () {
    cancelled.abort();
    reader.abort();
  };
}

/* Whether an image given to the terminal `t` gets an answer: it goes into the session, or, from a
   session that has not registered yet, a refusal. Otherwise pastes and drops are the browser's. */
function answersImages(t) {
  return !!t && (!!t.line || (!!BoardStore.images.value && startingName(t.sid) !== null));
}

/* `transfer` is a paste's or a drop's DataTransfer. */
function handedOver(transfer, dropped) {
  return ImageAttach.handedOver(
    { text: transfer.getData("text/plain"), files: Array.from(transfer.files) },
    dropped,
  );
}

function stopEvent(e) {
  e.preventDefault();
  e.stopPropagation();
}

function pasteIntoTerminal(e) {
  var t = TerminalStore.terminal.value;
  if (!answersImages(t) || !e.clipboardData) return;
  var handed = handedOver(e.clipboardData, false);
  var action = t.pasteKey ? t.pasteKey.pasted(handed.kind) : handed.kind;
  if (action !== "images" && action !== "ignore") return;
  stopEvent(e);
  if (action === "images") giveImages("terminal", handed.images);
}

function pasteIntoMessageBox(e) {
  if (!answersImages(TerminalStore.terminal.value) || !e.clipboardData) return;
  var handed = handedOver(e.clipboardData, false);
  if (handed.kind !== "images") return;
  stopEvent(e);
  giveImages("message-box", handed.images);
}

/* Takes files dragged onto `zone`, never dragged text. A drop without images is taken too, or the
   browser would leave the page to open the file. */
function takeDrops(zone, from) {
  function takes(e) {
    return (
      answersImages(TerminalStore.terminal.value) &&
      Array.from(e.dataTransfer.types).indexOf("Files") >= 0
    );
  }
  zone.addEventListener("dragover", function (e) {
    if (!takes(e)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "copy";
    zone.classList.toggle("drop-target", !!TerminalStore.terminal.value.line);
  });
  zone.addEventListener("dragleave", function (e) {
    if (!zone.contains(e.relatedTarget)) zone.classList.remove("drop-target");
  });
  zone.addEventListener("drop", function (e) {
    zone.classList.remove("drop-target");
    if (!takes(e)) return;
    stopEvent(e);
    var images = handedOver(e.dataTransfer, true).images;
    if (images.length) giveImages(from, images);
  });
}

/* The one way in for images, whether pasted, dropped or chosen. `from` is as
   ImageAttach.destination() takes it, and is judged now, not when the images are ready. */
function giveImages(from, files) {
  var t = TerminalStore.terminal.value;
  clearFinishedStatus();
  if (t && !t.line) {
    refuseImages([ImageAttach.SENTENCES.notRegistered]);
    return;
  }
  var field = $("message-text");
  var destination = ImageAttach.destination({
    from: from,
    messageFocused: document.activeElement === field,
    messageText: field.value,
    pending: ImageStore.pending.value.list().length,
  });
  ImageStore.intake.value.give(files, function (images, refusals) {
    /* A session followed to its new id has a new terminal and line; as with images already in
       the line, those not yet in the prompt then wait at the message box. */
    if (destination === "prompt" && t && t === TerminalStore.terminal.value) pasteImages(t, images);
    else if (ImageStore.pending.value.add(images).length)
      refusals = refusals.concat(ImageAttach.SENTENCES.tooMany);
    renderPendingImages();
    if (refusals.length) refuseImages(refusals);
  });
  enableControlInputs(!!t && t.connected);
}

function pasteImages(t, images) {
  if (!images.length) return;
  holdPendingImages(true);
  t.line.pasteImages(
    images.map(function (image) {
      return ImageStore.pending.value.enter(image);
    }),
  );
}

/* Calls `done(refusal)` or `done(null, image)` with the image in the form the server takes. */
function prepareImage(file, done) {
  var limits = BoardStore.images.value;
  file
    .arrayBuffer()
    .then(function (data) {
      var form = ImageAttach.sendForm(new Uint8Array(data), limits);
      if (form === "asIs") return file;
      /* Under the file's name, which its card shows. */
      return madeSmaller(file).then(function (smaller) {
        return new File([smaller], file.name, { type: smaller.type });
      });
    })
    .then(
      function (image) {
        if (ImageAttach.fits(image.size, limits)) done(null, image);
        else done(ImageAttach.SENTENCES.tooLarge);
      },
      function () {
        done(ImageAttach.SENTENCES.unreadable);
      },
    );
}

function madeSmaller(file) {
  return createImageBitmap(file).then(function (bitmap) {
    var size = ImageAttach.drawnSize(bitmap.width, bitmap.height);
    var canvas = document.createElement("canvas");
    canvas.width = size.width;
    canvas.height = size.height;
    var context = canvas.getContext("2d");
    /* A JPEG has no transparency, and without this it would turn black. */
    context.fillStyle = "#fff";
    context.fillRect(0, 0, size.width, size.height);
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, 0, 0, size.width, size.height);
    bitmap.close();
    return new Promise(function (resolve, reject) {
      canvas.toBlob(
        function (blob) {
          /* Frees the pixels now rather than at the next garbage collection. */
          canvas.width = canvas.height = 0;
          if (blob) resolve(blob);
          else reject(new Error("the canvas gave no JPEG"));
        },
        "image/jpeg",
        0.9,
      );
    });
  });
}

/* A refusal must outlast the sentences about images under way, also those that start after it. */
function refuseImages(sentences) {
  ImageStore.imageRefusals.value = Array.from(
    new Set(ImageStore.imageRefusals.value.concat(sentences)),
  );
  if (!ImageStore.statusUnderWay.value) showImageStatus(null);
}

/* Null clears the status line. A sentence about work still under way cannot be closed. */
function showImageStatus(sentence, underWay) {
  var line = $("image-status");
  var offersTextAlone = sentence === ImageAttach.SENTENCES.mayBeInPrompt;
  if (!underWay) {
    sentence = (sentence ? [sentence] : []).concat(ImageStore.imageRefusals.value).join(" · ");
  }
  ImageStore.statusUnderWay.value = !!sentence && !!underWay;
  var appears = line.classList.contains("shown") !== !!sentence;
  var text = line.querySelector(".image-status-text");
  line.classList.toggle("shown", !!sentence);
  line.querySelector(".mark").hidden = !ImageStore.statusUnderWay.value;
  text.textContent = sentence || "";
  text.scrollTop = 0;
  line.querySelector(".image-status-alone").hidden = !offersTextAlone;
  line.querySelector(".image-status-close").hidden = !sentence || ImageStore.statusUnderWay.value;
  fitImageStatus();
  /* In the flow, a line that comes or goes changes the terminal's room. */
  if (appears && LayoutStore.shortUpright.value) rescaleTerminalSoon();
}

/* Keeps the status line within what is seen above its lower edge. A text that does not fit
   scrolls, and only then does the line take the pointer and the focus from the terminal under
   it. */
function fitImageStatus() {
  var line = $("image-status");
  var text = line.querySelector(".image-status-text");
  if (!text) return;
  var shown = line.classList.contains("shown");
  var room = "";
  if (shown) {
    room =
      PageLayout.statusRoom({
        viewTop: $("control").getBoundingClientRect().top,
        covered: barBottom(),
        bottom: line.getBoundingClientRect().bottom,
      }) + "px";
  }
  writeProperty(line, "max-height", room);
  var scrolls = shown && text.scrollHeight > text.clientHeight;
  line.classList.toggle("scrolls", scrolls);
  if (scrolls) text.tabIndex = 0;
  else text.removeAttribute("tabindex");
}

function clearFinishedStatus() {
  if (ImageStore.statusUnderWay.value) return;
  ImageStore.imageRefusals.value = [];
  showImageStatus(null);
}

/* The warning with "Send the text alone" gives way to the one for an empty message box. */
function withdrawTextAlone() {
  if ($("image-status").querySelector(".image-status-alone").hidden) return;
  showImageStatus(ImageAttach.SENTENCES.mayBeInPromptNoText);
}

/* Updated in place by the entries' ids, so that nothing under a finger or the focus is
   replaced. */
function renderPendingImages() {
  var row = $("pending-images");
  var entries = ImageStore.pending.value.list();
  var had = row.children.length > 0;
  var nodes = new Map();
  Array.from(row.children).forEach(function (node) {
    nodes.set(Number(node.dataset.id), node);
  });
  var shown = entries.map(function (entry) {
    var node = nodes.get(entry.id) || pendingImageNode(entry);
    nodes.delete(entry.id);
    return node;
  });
  nodes.forEach(function (node) {
    URL.revokeObjectURL(node.querySelector("img").src);
    node.remove();
  });
  shown.forEach(function (node, at) {
    describePendingImage(node, entries[at], at + 1);
    if (row.children[at] !== node) row.insertBefore(node, row.children[at] || null);
  });
  enableControlInputs(!!TerminalStore.terminal.value && TerminalStore.terminal.value.connected);
  if (had !== entries.length > 0) rescaleTerminalSoon();
}

function pendingImageNode(entry) {
  return h(
    "div",
    { class: "pending-image", role: "listitem", "data-id": entry.id },
    h("img", { src: URL.createObjectURL(entry.image), alt: "" }),
    h(
      "span",
      { class: "pending-text" },
      h("span", { class: "pending-name" }),
      h(
        "span",
        { class: "pending-state", "aria-hidden": "true" },
        h("span", { class: "mark" }),
        h("span", { class: "pending-state-words" }),
      ),
      h("span", { class: "visually-hidden" }),
    ),
    h(
      "button",
      {
        type: "button",
        class: "btn quiet pending-remove",
        onpointerdown: keepFocus,
        onclick: function () {
          ImageStore.pending.value.remove(entry.id);
          renderPendingImages();
        },
      },
      icon("close"),
    ),
  );
}

/* The mark of each state of a pending image: its icon and its tone. */
var PENDING_MARKS = {
  waiting: { icon: "ring", tone: "" },
  sending: { icon: "disc", tone: " ok" },
  failed: { icon: "cross", tone: " bad" },
};

function describePendingImage(node, entry, position) {
  var state =
    entry.state === "failed"
      ? "failed: " + entry.reason
      : entry.state === "sending"
        ? "being sent"
        : "waiting";
  var described = "Image " + position + ", " + state;
  var name = node.querySelector(".pending-name");
  if (node.dataset.state !== entry.state) {
    var mark = node.querySelector(".mark");
    mark.className = "mark" + PENDING_MARKS[entry.state].tone;
    mark.replaceChildren(icon(PENDING_MARKS[entry.state].icon));
    node.dataset.state = entry.state;
  }
  writeText(name, entry.image.name || "Image " + position);
  name.title = name.textContent;
  writeText(node.querySelector(".pending-state-words"), state);
  node.querySelector(".pending-state").title = described;
  node.querySelector(".visually-hidden").textContent = described;
  node.querySelector("button").setAttribute("aria-label", "Remove image " + position);
}

function dropPendingImages() {
  ImageStore.pickerStale.value = true;
  ImageStore.intake.value.drop();
  ImageStore.imageRefusals.value = [];
  ImageStore.pendingHeld.value = false;
  ImageStore.pendingPlacement.value = null;
  ImageStore.pending.value.clear();
  showImageStatus(null);
  renderPendingImages();
  /* At once, so that a terminal opened next is measured without the row. */
  placePendingImages();
}

/* While held, the room the row and the message box take stays as it is, even once they are
   empty. */
function holdPendingImages(held) {
  ImageStore.pendingHeld.value = held;
  if (!held) growMessageBox();
}

function visibleHeight() {
  return window.visualViewport ? window.visualViewport.height : window.innerHeight;
}

/* Whether the row was last placed in the viewport as it is now. */
function placedInThisViewport() {
  var placed = ImageStore.pendingPlacement.value;
  return !!placed && placed.width === window.innerWidth && placed.height === visibleHeight();
}

function placePendingImages() {
  showPendingRow(pendingPlacement());
}

/* Shows the row where `placement` says and then runs `sizeInputs`, if given. A row that comes,
   goes or moves can change the page's height. One that stays does not, so the lists are not
   measured at every key typed. */
function showPendingRow(placement, sizeInputs) {
  var row = $("pending-images");
  var hidden = placement.place === "none";
  var over = placement.place === "over";
  ImageStore.pendingPlacement.value = placement;
  function show() {
    row.hidden = hidden;
    row.classList.toggle("over", over);
    if (sizeInputs) sizeInputs();
  }
  if (row.hidden === hidden && row.classList.contains("over") === over) show();
  else keepPlace(show);
  fitImageStatus();
}

/* Where PageLayout.pendingRow() puts the row. In the compact view the message box must be one
   line high here. */
function pendingPlacement() {
  var row = $("pending-images");
  var inputs = row.parentNode;
  var frame = $("terminal-frame");
  var style = getComputedStyle(frame);
  var gap = parseFloat(getComputedStyle(inputs).rowGap) || 0;
  var inFlow = !row.hidden && !row.classList.contains("over");
  return PageLayout.pendingRow(ImageStore.pendingPlacement.value, {
    images: ImageStore.pending.value.list().length,
    held: ImageStore.pendingHeld.value,
    compact: LayoutStore.compact.value,
    width: window.innerWidth,
    height: visibleHeight(),
    above:
      frame.getBoundingClientRect().top -
      $("control").getBoundingClientRect().top +
      barHeight() +
      (frame.offsetHeight - frame.clientHeight) +
      parseFloat(style.paddingTop) +
      parseFloat(style.paddingBottom),
    inputs: inputs.getBoundingClientRect().height - (inFlow ? row.offsetHeight + gap : 0),
    row: parseFloat(cssValue("--pending-height")) + gap,
  });
}

function terminalMessage(t, text) {
  var frame;
  try {
    frame = JSON.parse(text);
  } catch (e) {
    return;
  }
  if (!frame || typeof frame !== "object") return;
  if (frame.type === "reset") t.queue.reset();
  else if (frame.type === "size" && frame.cols >= 1 && frame.rows >= 1)
    t.queue.size(frame.cols, frame.rows);
  else if (frame.type === "responder") t.queue.responder(frame.responder === true);
  else if (frame.type === "ended") {
    dropTerminalSocket(t);
    if (startingName(t.sid) !== null) {
      /* The terminal keeps its last screen, which may say why the program ended. */
      startingSessionEnded(t.sid, frame.exitCode);
      return;
    }
    TerminalStore.terminalEnded.value = t.sid;
    showTerminalState(t, { line: "Ended" });
    redraw();
  }
}

/* The session host sends terminal queries only to the responder, yet a query already on its
   way when this viewer stops being the responder still arrives, so the emulator answers only
   while this viewer is the responder. The queries are those the session host filters. */
function answerQueriesOnlyAsResponder(t) {
  var parser = t.term.parser;
  function swallow() {
    return !t.responder;
  }
  function swallowWhen(test) {
    return function (params) {
      return test(params) && swallow();
    };
  }
  function bare(params) {
    return params.length === 0 || (params.length === 1 && params[0] === 0);
  }
  function any() {
    return true;
  }
  function windowReport(params) {
    return [11, 13, 14, 15, 16, 18, 19, 20, 21].indexOf(params[0]) >= 0;
  }
  function parameterReport(params) {
    return bare(params) || (params.length === 1 && params[0] === 1);
  }
  [
    [{ final: "c" }, bare],
    [{ prefix: ">", final: "c" }, bare],
    [{ prefix: "=", final: "c" }, bare],
    [{ final: "n" }, any],
    [{ prefix: "?", final: "n" }, any],
    [{ intermediates: "$", final: "p" }, any],
    [{ prefix: "?", intermediates: "$", final: "p" }, any],
    [{ prefix: "?", final: "u" }, bare],
    [{ prefix: ">", final: "q" }, bare],
    [{ final: "t" }, windowReport],
    [{ final: "x" }, parameterReport],
    [{ prefix: "?", final: "m" }, any],
  ].forEach(function (query) {
    parser.registerCsiHandler(query[0], swallowWhen(query[1]));
  });
  parser.registerEscHandler({ final: "Z" }, swallow);
  parser.registerDcsHandler({ intermediates: "$", final: "q" }, swallow);
  parser.registerDcsHandler({ intermediates: "+", final: "q" }, swallow);
  [4, 5, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 52].forEach(function (ident) {
    parser.registerOscHandler(ident, function (data) {
      return data.split(";").pop() === "?" && swallow();
    });
  });
}

/* The room PageLayout.terminalPlace() leaves the terminal. */
function terminalRoom() {
  var frame = $("terminal-frame");
  var box = frame.getBoundingClientRect();
  var style = getComputedStyle(frame);
  var place = PageLayout.terminalPlace({
    compact: LayoutStore.compact.value,
    visibleHeight: visibleHeight(),
    scrollY: scrollerOf($("control")).scrollTop,
    view: $("control").getBoundingClientRect(),
    frame: box,
    inputsHeight: document.querySelector(".control-input").getBoundingClientRect().height,
    contentBottom: $("control-live").getBoundingClientRect().bottom,
    bottomGap: CONTROL_BOTTOM_GAP,
  });
  return TerminalSize.room({
    width: frame.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight),
    viewportTop: place.viewportTop,
    viewportHeight: place.viewportHeight,
    frameTop: place.frameTop,
    below: place.below,
    frameBorders: frame.offsetHeight - frame.clientHeight,
    framePadding: parseFloat(style.paddingTop) + parseFloat(style.paddingBottom),
  });
}

/* One cell of the terminal at scale 1, or null while it has no size. */
function terminalCell(t) {
  var screen = t.term.element.querySelector(".xterm-screen");
  var cell = {
    width: cellWidth(t.term.options.fontSize, t.term.options.fontFamily),
    height: screen.offsetHeight / t.term.rows,
  };
  return cell.width && cell.height ? cell : null;
}

/* The terminal size the page's room holds, or null. */
function fittingSize(t) {
  return TerminalSize.fit(terminalRoom(), terminalCell(t));
}

/* The terminal keeps the session size and is scaled down to the room it has, but not below the
   height of the fewest rows the page asks for. offsetWidth and offsetHeight ignore the
   transform. Where the room is lower than that, the compact view cuts the frame to the room, so
   that the message box and the key row stay in view; elsewhere the page scrolls. */
function rescaleTerminal(t) {
  var rendered = t.term.element;
  var room = terminalRoom();
  if (!room || !rendered || !rendered.offsetWidth || !rendered.offsetHeight) return;
  var height = Math.max(
    room.height,
    (TERMINAL_MIN_ROWS * rendered.offsetHeight) / t.term.rows,
  );
  var scale = Math.min(room.width / rendered.offsetWidth, height / rendered.offsetHeight, 1);
  t.scale = scale;
  t.frameRoom = LayoutStore.compact.value ? room.height : Infinity;
  placeTerminal(t);
}

/* Gives the frame its height, and moves the terminal up in a frame lower than itself so that
   the cursor's row shows. */
function placeTerminal(t) {
  var drawn = t.term.element.offsetHeight * t.scale;
  var buffer = t.term.buffer.active;
  var row = buffer.baseY + buffer.cursorY - buffer.viewportY;
  var shownRow = Math.max(0, Math.min(row, t.term.rows - 1));
  var frame = PageLayout.terminalFrame({
    room: t.frameRoom,
    drawn: drawn,
    cursorBottom: ((shownRow + 1) * drawn) / t.term.rows,
  });
  t.cut = frame.height < drawn;
  t.scaled.style.transform =
    (frame.shift ? "translateY(" + -frame.shift + "px) " : "") + "scale(" + t.scale + ")";
  $("terminal-frame").style.height = frame.height + "px";
}

/* A finger dragged over the terminal becomes one line-mode wheel event on its screen per row of
   travel, which xterm.js scrolls by or reports to the program, as it does a mouse wheel: a
   program that reports the mouse gets one wheel report per row. The terminal is scaled, so the
   finger's distance is counted in the terminal's own pixels. xterm.js's own touch handling
   would scroll a second time, at the wrong cell when scaled, and cancels the touch, so a tap
   would give no click; the touch events therefore stop at the frame. */
function startTerminalTouch(e) {
  e.stopPropagation();
  TerminalStore.touch.value =
    e.touches.length === 1
      ? { x: e.touches[0].clientX, y: e.touches[0].clientY, pending: 0, travelled: 0 }
      : null;
}

function moveTerminalTouch(e) {
  e.stopPropagation();
  var t = TerminalStore.terminal.value;
  var drag = TerminalStore.touch.value;
  if (!t || !drag || e.touches.length !== 1) {
    TerminalStore.touch.value = null;
    return;
  }
  var touch = e.touches[0];
  var up = drag.y - touch.clientY;
  var across = drag.x - touch.clientX;
  drag.x = touch.clientX;
  drag.y = touch.clientY;
  drag.travelled += Math.abs(up) + Math.abs(across);
  if (Math.abs(up) < Math.abs(across)) return;
  e.preventDefault();
  drag.pending += up / t.scale;
  var screen = t.term.element.querySelector(".xterm-screen");
  var point = unscaledPoint(t, touch.clientX, touch.clientY);
  var step = screen.offsetHeight / t.term.rows;
  if (!step) return;
  while (Math.abs(drag.pending) >= step) {
    var sign = drag.pending > 0 ? 1 : -1;
    drag.pending -= sign * step;
    /* A line-mode delta of one is exactly one report to a program that reports the mouse. The
       viewport scrolls by wheelDelta where the browser has it, which keeps its rate per pixel
       of travel, and Chrome derives a constructed event's from delta with the opposite sign to
       a real one's. */
    screen.dispatchEvent(
      new WheelEvent("wheel", {
        deltaY: sign,
        deltaMode: WheelEvent.DOM_DELTA_LINE,
        wheelDeltaY: -sign * step,
        clientX: point.x,
        clientY: point.y,
        bubbles: true,
        cancelable: true,
      }),
    );
  }
}

/* A tap focuses the terminal, which opens the on-screen keyboard; a drag does not, and must
   not end in a click either. */
function endTerminalTouch(e) {
  e.stopPropagation();
  var drag = TerminalStore.touch.value;
  TerminalStore.touch.value = null;
  if (!drag) return;
  if (drag.travelled >= TERMINAL_TAP_SLOP) e.preventDefault();
  else if (e.type === "touchend" && TerminalStore.terminal.value)
    TerminalStore.terminal.value.term.focus();
}

/* Where a point on the scaled terminal lies on the unscaled one. */
function unscaledPoint(t, clientX, clientY) {
  var r = t.term.element.querySelector(".xterm-screen").getBoundingClientRect();
  return { x: r.left + (clientX - r.left) / t.scale, y: r.top + (clientY - r.top) / t.scale };
}

function unscalePointerEvent(e) {
  if (!e.isTrusted) return;
  var held =
    TerminalStore.terminalButtonHeld.value && (e.type === "mousemove" || e.type === "mouseup");
  if (e.type === "mouseup") TerminalStore.terminalButtonHeld.value = false;
  var t = TerminalStore.terminal.value;
  if (!t || t.scale >= 1) return;
  if (!held && !t.term.element.contains(e.target)) return;
  if (e.type === "mousedown") TerminalStore.terminalButtonHeld.value = true;
  e.stopImmediatePropagation();
  var point = unscaledPoint(t, e.clientX, e.clientY);
  var init = {
    bubbles: e.bubbles,
    cancelable: e.cancelable,
    composed: e.composed,
    view: e.view,
    detail: e.detail,
    screenX: e.screenX,
    screenY: e.screenY,
    clientX: point.x,
    clientY: point.y,
    ctrlKey: e.ctrlKey,
    shiftKey: e.shiftKey,
    altKey: e.altKey,
    metaKey: e.metaKey,
    button: e.button,
    buttons: e.buttons,
    relatedTarget: e.relatedTarget,
  };
  var copy;
  if (e.type === "wheel") {
    init.deltaX = e.deltaX;
    init.deltaY = e.deltaY;
    init.deltaZ = e.deltaZ;
    init.deltaMode = e.deltaMode;
    /* Constructed, wheelDelta would not match the original's; see moveTerminalTouch. */
    init.wheelDeltaX = e.wheelDeltaX;
    init.wheelDeltaY = e.wheelDeltaY;
    copy = new WheelEvent(e.type, init);
  } else {
    copy = new MouseEvent(e.type, init);
  }
  if (!e.target.dispatchEvent(copy)) e.preventDefault();
}

function keyHint(keys, label) {
  return h(
    "span",
    null,
    keys.map(function (k) {
      return [h("kbd", { text: k }), " "];
    }),
    label,
  );
}

function writeText(el, text) {
  if (el.textContent !== String(text)) el.textContent = text;
}

function writeProperty(el, name, value) {
  if (el.style.getPropertyValue(name) !== value) el.style.setProperty(name, value);
}

/* ---------- on-screen keyboard ---------- */

/* The message box counts; the terminal's own textarea, also in the Control view, does not. */
function isTextEntry(el) {
  return (
    !!el &&
    (el === searchInput() ||
      el === $("message-text") ||
      (isTextField(el) && (isInDecisions(el) || isInStartForm(el))))
  );
}

/* Only on a touch screen, where a keyboard takes half the view: the page resizes after the
   field has gained focus, so the field is brought back into view on that resize as well. The
   message box is pinned above the keyboard anyway; what comes into view with it is the
   terminal it talks to. */
function keepFieldInView() {
  var field = document.activeElement;
  if (!isTextEntry(field) || !matchMedia("(pointer: coarse)").matches) return;
  /* The compact view is the visible viewport already; the start form over it scrolls by itself. */
  if (LayoutStore.compact.value && !isInStartForm(field)) return;
  if (field === $("message-text"))
    $("terminal-frame").scrollIntoView({ block: "start" });
  else field.scrollIntoView({ block: "center" });
}

/* A keyboard that overlays the page instead of resizing it (iOS Safari) covers the bottom of
   the layout viewport; the pinned message box and key row are lifted by what is covered. */
function followKeyboard() {
  var viewport = window.visualViewport;
  var covered =
    viewport.scale > 1
      ? 0
      : Math.max(0, Math.round(window.innerHeight - viewport.height - viewport.offsetTop));
  document.documentElement.style.setProperty("--keyboard-inset", covered + "px");
}

/* The compact Control view is fixed to the visible viewport. */
function followVisibleViewport() {
  var viewport = window.visualViewport;
  var root = document.documentElement.style;
  root.setProperty("--visible-top", (viewport ? viewport.offsetTop : 0) + "px");
  root.setProperty(
    "--visible-height",
    (viewport ? viewport.height : window.innerHeight) + "px",
  );
  LayoutStore.shortUpright.value = PageLayout.shortUpright({
    width: window.innerWidth,
    height: visibleHeight(),
  });
  writeCompactView();
}

/* Starts the settle time afresh when the window's width or the visible viewport's height is not
   what it was. No event says that they have stopped changing, so the timer's end works out the
   keyboard again. The first measures count as settled. */
function followViewportSize(width, height) {
  var seen = LayoutStore.viewportSeen.value;
  LayoutStore.viewportSeen.value = { width: width, height: height };
  if (!seen || (seen.width === width && seen.height === height)) return;
  clearTimeout(LayoutStore.viewportSettling.value);
  LayoutStore.viewportSettling.value = setTimeout(function () {
    LayoutStore.viewportSettling.value = null;
    updateKeyboard();
  }, PageLayout.KEYBOARD_SETTLE_MS);
}

/* Works out again whether the on-screen keyboard is open. When that changes, the compact view
   takes the parts it shows with or without the keyboard, and the session is resized to the
   room left once that has settled. The same goes for a keyboard that leaves too little for the bar
   or for more than the part being typed in, and for which part that is. */
function updateKeyboard() {
  var width = window.innerWidth;
  var height = visibleHeight();
  followViewportSize(width, height);
  var field = document.activeElement;
  var wasOpen = !!LayoutStore.keyboard.value && LayoutStore.keyboard.value.open;
  var wasLow = LayoutStore.low.value;
  var wasSqueezed = LayoutStore.squeezed.value;
  var hadMessageFocus = LayoutStore.messageFocused.value;
  LayoutStore.keyboard.value = PageLayout.nextKeyboard(LayoutStore.keyboard.value, {
    finePointer: finePointer.matches,
    textFocused:
      !!field &&
      (field === $("message-text") ||
        (!!TerminalStore.terminal.value && field === TerminalStore.terminal.value.term.textarea)),
    width: width,
    visibleHeight: height,
    settled: LayoutStore.viewportSettling.value === null,
  });
  var room = { keyboardOpen: LayoutStore.keyboard.value.open, visibleHeight: height };
  LayoutStore.low.value = PageLayout.lowWithKeyboard(room);
  LayoutStore.squeezed.value = PageLayout.squeezed(room);
  LayoutStore.messageFocused.value = field === $("message-text");
  if (
    LayoutStore.keyboard.value.open === wasOpen &&
    LayoutStore.low.value === wasLow &&
    LayoutStore.squeezed.value === wasSqueezed &&
    !(LayoutStore.low.value && LayoutStore.messageFocused.value !== hadMessageFocus)
  )
    return;
  showSessionMenu(false);
  applyControlParts(drawParts());
  measureBar();
  placeStartForm();
  revealNewCurrentTab();
  rescaleTerminalSoon();
}

/* During focusout the focus has not reached the next field yet. */
document.addEventListener("focusout", function () {
  setTimeout(updateKeyboard, 0);
});
finePointer.addEventListener("change", updateKeyboard);
window.addEventListener("resize", followVisibleViewport);
window.addEventListener("resize", updateKeyboard);
if (window.visualViewport) {
  window.visualViewport.addEventListener("resize", followKeyboard);
  window.visualViewport.addEventListener("scroll", followKeyboard);
  window.visualViewport.addEventListener("resize", followVisibleViewport);
  /* After the start form over the compact view has its new height. */
  window.visualViewport.addEventListener("resize", keepFieldInView);
  window.visualViewport.addEventListener("resize", updateKeyboard);
  window.visualViewport.addEventListener("scroll", followVisibleViewport);
}
followVisibleViewport();
updateKeyboard();

followKeys();

/* ---------- notifications and other tabs ---------- */

followNotifications(openTappedNotice);

window.addEventListener("storage", function (e) {
  followStoredWidth(e.key);
  if (e.key === Remembered.TERMINAL_KEY || e.key === null) {
    readTerminalClosed();
    requestRedraw();
  }
});

/* ---------- boot ---------- */

followHolds();
followCursor();

followAddress();

followTime();

/* ---------- a session just started ---------- */

/* The session that has just started, on screen before it registers. The board is asked first, as
   the terminal is connected only once the board lists the session. */
function openStartingSession(started) {
  var id = STARTING + started.name;
  refresh()
    .catch(function () {})
    .then(function () {
      if (started.generation !== StartFormStore.start.value.generation) return;
      closeStartForm();
      /* An ended session of the same name may still be on screen; its terminal is not this one's. */
      if (SelectionStore.sid.value === id) {
        selectSession(null, "decisions");
        redraw();
      }
      put(StartFormStore.startsMade, id, { asked: started.asked, warning: started.warning });
      openSession(id);
      if (started.warning) setNote(started.warning);
      followStarting(null);
    });
}

buildMessageBox();
buildKeyRow();
buildImageControls();
$("terminal-frame").addEventListener("click", function () {
  if (TerminalStore.terminal.value) TerminalStore.terminal.value.term.focus();
});
$("terminal-frame").addEventListener("focusin", function () {
  TerminalStore.terminalFocused.value = true;
  showTerminalKeys();
});
$("terminal-frame").addEventListener("focusout", function () {
  TerminalStore.terminalFocused.value = false;
  if (TerminalStore.terminal.value && TerminalStore.terminal.value.pasteKey)
    TerminalStore.terminal.value.pasteKey.cancel();
  showTerminalKeys();
});
/* Ahead of xterm.js, which pastes text and stops the event. */
$("terminal-frame").addEventListener("paste", pasteIntoTerminal, { capture: true });
$("message-box").addEventListener("paste", pasteIntoMessageBox);
takeDrops($("terminal-frame"), "terminal");
takeDrops($("message-box"), "message-box");
$("terminal-frame").addEventListener("touchstart", startTerminalTouch, { passive: true });
$("terminal-frame").addEventListener("touchmove", moveTerminalTouch, { passive: false });
$("terminal-frame").addEventListener("touchend", endTerminalTouch);
$("terminal-frame").addEventListener("touchcancel", endTerminalTouch);
/* xterm.js finds the cell under the pointer from the screen's on-screen rectangle, which the
   scaling shrinks, but divides by the unscaled cell size; so pointer events on a scaled
   terminal are replaced, before anything else sees them, with copies at the unscaled point. */
[
  "mousedown",
  "mouseup",
  "mousemove",
  "click",
  "dblclick",
  "auxclick",
  "contextmenu",
  "wheel",
].forEach(function (type) {
  window.addEventListener(type, unscalePointerEvent, { capture: true, passive: false });
});
function rescaleTerminalSoon() {
  requestAnimationFrame(function () {
    if (LayoutStore.compact.value) sizeMessageBox();
    else placePendingImages();
    if (TerminalStore.terminal.value) {
      rescaleTerminal(TerminalStore.terminal.value);
      TerminalStore.terminal.value.size.roomChanged();
    }
    /* After the frame has its height, which outside the compact view moves the line. */
    fitImageStatus();
    drawHandleValues();
  });
}
window.addEventListener("resize", updateLayout);
finePointer.addEventListener("change", updateLayout);
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", paintTerminal);
new MutationObserver(paintTerminal).observe(document.documentElement, {
  attributeFilter: ["data-theme"],
});
if (document.fonts) {
  document.fonts.ready.then(updateLayout);
  document.fonts.addEventListener("loadingdone", updateLayout);
}
$("terminal-close").prepend(icon("terminal-close"));
$("terminal-close").addEventListener("click", function () {
  closeControlView(true);
  focusRailButton();
});
window.addEventListener("resize", rescaleTerminalSoon);
if (window.visualViewport) window.visualViewport.addEventListener("resize", rescaleTerminalSoon);
if (document.fonts) document.fonts.ready.then(rescaleTerminalSoon);
/* A row drawn while the symbols font was still loading can keep the fallback glyph. */
if (document.fonts) {
  document.fonts.addEventListener("loadingdone", function () {
    if (TerminalStore.terminal.value)
      TerminalStore.terminal.value.term.refresh(
        0,
        TerminalStore.terminal.value.term.rows - 1,
      );
  });
}
window.addEventListener("online", wakeTerminal);

readStoredWidths();
readTerminalClosed();
readStoredFolds();
redraw();
updateLayout();
NotificationStore.readSwitchFacts();
openPush();
startPolling();
readAddresses();
window.addEventListener("focus", function () {
  if (TerminalStore.terminal.value) TerminalStore.terminal.value.size.focused(true);
});
window.addEventListener("blur", function () {
  if (TerminalStore.terminal.value) TerminalStore.terminal.value.size.focused(false);
});
window.addEventListener("pagehide", function () {
  if (TerminalStore.terminal.value) TerminalStore.terminal.value.size.visible(false);
});
["pointerdown", "keydown"].forEach(function (type) {
  $("control-live").addEventListener(
    type,
    function (e) {
      /* A key the page presses itself says nothing about where the user is. */
      if (TerminalStore.terminal.value && e.isTrusted) TerminalStore.terminal.value.size.used();
    },
    { capture: true, passive: true },
  );
});
document.addEventListener("visibilitychange", function () {
  if (TerminalStore.terminal.value) TerminalStore.terminal.value.size.visible(!document.hidden);
  wakeTerminal();
  if (document.hidden) return;
  if (BoardStore.phase.value === "ready") requestRedraw();
  NotificationStore.readSwitchFacts();
  openPush();
  poll();
});
