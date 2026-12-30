/* The page's layout logic: the arrangement of the page, which of the three panes of the side-by-side
   layout (the sessions list, a session's Overview and its Control view) are open or closed to a
   rail and how wide they are, what the keys and values of the two dividers are, what to show for a
   session, which parts of the page surround the terminal, what a low screen or an open on-screen
   keyboard leaves of them, how high the terminal's frame, the message box and the status line are,
   where the wheel goes over the start form, how far a key or the wheel scrolls a box, and which key
   chord leaves the terminal. */

import * as TerminalSize from "./terminal-size.ts";

/* The page's own measures, in CSS pixels. `handle` is the width of a divider and `rail` that of a
   closed pane. `frameSides` is what the borders and paddings of the terminal's frame take at the
   left and the right together. `cellWidth` is the unrounded width of one terminal cell, and the
   terminal draws Math.round(cols * cellWidth) pixels. `insets` is what the screen's safe areas take
   from the panes at the left and the right together. */
type Measures = {
  handle: number;
  rail: number;
  frameSides: number;
  cellWidth: number;
  insets?: number;
};

/* Measures as they were read from the page, of which any may be missing. */
type ReadMeasures = Partial<Measures> | null | undefined;

/* How narrow and how wide a divider makes the part before it. */
type Limits = { min: number; max: number };

/* The limits of the sessions list, and its width without a stored one. */
type SessionsRoom = Limits & { standard: number };

/* The limits of the Overview half, its width without a split, and the width of both halves. */
type Halves = Limits & { span: number; standard: number };

type DividerKey = {
  key: string;
  shiftKey?: boolean;
  ctrlKey?: boolean;
  altKey?: boolean;
  metaKey?: boolean;
};

type DividerAction = { width: number } | { reset: true };

type DividerValues = { now: number; min: number; max: number; text: string };

/* "desk": the sessions list and both views side by side, each in its pane. "phone": one thing at a
   time. */
type Arrangement = "desk" | "phone";

type PointerAndPlace = { arrangement: Arrangement; finePointer: boolean };

type View = "overview" | "control";

/* `state` is what the Control view of the session can show, null without a readable session, and
   `fits` is allPanesFit(). */
type ViewsInput = {
  arrangement: Arrangement;
  state: "unlinked" | "ended" | "live" | null;
  view: View;
  starting: boolean;
  terminalClosed: boolean;
  sessionsClosed: boolean;
  fits: boolean;
};

/* The views on screen, and which panes are closed to a rail. */
type ShownViews = {
  overview: boolean;
  control: boolean;
  controlRail: boolean;
  sessionsRail: boolean;
};

/* The panes that close to a rail. */
type ClosingPane = "sessions" | "control";

/* What the user has closed, as it is remembered on the device. */
type ClosedPanes = { terminalClosed: boolean; sessionsClosed: boolean };

type PanePress = {
  pane: ClosingPane;
  open: boolean;
  fits: boolean;
  controlReachable: boolean;
};

type KeyboardHeights = {
  finePointer: boolean;
  textFocused: boolean;
  visibleHeight: number;
  tallestHeight: number;
};

/* Heights of the visible viewport by window width. */
type Heights = Record<number, number>;

type Keyboard = {
  open: boolean;
  settledOpen: boolean;
  width: number | null;
  tallest: Heights;
  lowest: Heights;
};

type KeyboardInput = {
  finePointer: boolean;
  textFocused: boolean;
  width: number;
  visibleHeight: number;
  settled: boolean;
};

/* What an open on-screen keyboard types into: the message box or the terminal of the session, or any
   other field of the page. */
type KeyboardUse = "session" | "page";

type KeyboardRoom = { keyboardOpen: boolean; visibleHeight: number };

type SheetRoom = "short" | "scrolling-foot";

/* What the browser says of the visible viewport. */
type VisibleViewport = { height: number; offsetTop: number; scale: number };

/* In the window, in CSS pixels. */
type Box = { top: number; left: number; width: number; height: number };

type Span = { top: number; bottom: number };

/* The visible viewport, with its offset in the window as `top`. */
type SeenViewport = { top: number; height: number; scale: number };

/* What the browser says of where the visible viewport is: in the window (`offsetTop`), in the
   document (`pageTop`) and how far the document is scrolled. `windowHeight` is that of the window as
   laid out, which a keyboard over the page leaves as it is. */
type ViewportOffsets = {
  offsetTop: number;
  pageTop: number;
  scrollY: number;
  height: number;
  windowHeight: number;
};

/* `frame` is the page frame, which holds the pane, `placesRoom` what the bar of the places takes of
   the frame's lower end, and `inUse` is frameInUse(). The pane and the frame are as measured, and
   `frameTop` is where the frame stands in the window by the style sheet; without it the measured
   place is that. */
type SheetPlaceInput = {
  arrangement: Arrangement;
  pane: Box;
  frame: Box;
  frameTop?: number | null;
  placesRoom: number;
  inUse: boolean;
  viewport: SeenViewport | null;
};

type SheetPlace = { box: Box; lowerEdge: number };

/* `height` is null where the style sheet says it. */
type FramePlace = { top: number; height: number | null };

type PartsInput = {
  finePointer: boolean;
  arrangement: Arrangement;
  view: View;
  terminal: boolean;
  keyboardOpen: boolean;
  starting?: boolean;
  low?: boolean;
  squeezed?: boolean;
  messageFocused?: boolean;
  controlFocused?: boolean;
};

type ControlParts = {
  header: "full" | "none";
  bar: boolean;
  frame: boolean;
  keyRow: boolean;
  messageBox: boolean;
  messageGrows: "focus" | "focus-or-text";
  form: "over" | "block";
};

type PlaceInput = {
  compact: boolean;
  pane?: boolean;
  visibleHeight: number;
  scrollY: number;
  view: { top: number; height: number };
  frame: { top: number; bottom: number };
  inputsHeight: number;
  contentBottom: number;
  bottomGap: number;
};

type TerminalPlace = {
  viewportTop: number;
  viewportHeight: number;
  frameTop: number;
  below: number;
};

type PendingInput = {
  images: number;
  held: boolean;
  compact: boolean;
  width: number;
  height: number;
  above: number;
  inputs: number;
  row: number;
};

type PendingPlacement = {
  place: "none" | "room" | "over";
  width: number;
  height: number;
};

type ScrollBox = {
  scrollTop: number;
  clientHeight: number;
  scrollHeight: number;
};

type ScrollKey = {
  key: string;
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
};

type WheelTurn = { deltaY: number; deltaMode: number };

type ChordKey = {
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  code: string;
};

type ListedRow = { top: number; bottom: number; waiting: boolean };

/* The narrowest window, in CSS pixels, whose panes stand side by side; see arrangement(). */
var DESK_MIN_WIDTH = 900;

/* From this window width, in CSS pixels, the sessions list and the Overview are wider without a
   stored width. */
var ROOMY_WIDTH = 1300;

/* The columns the Overview's width without a split leaves the terminal at its own text size. */
var SIDE_BY_SIDE_COLUMNS = 80;

/* The fewest columns of a terminal in a pane. */
var PANE_MIN_COLUMNS = 40;

/* The widest, in CSS pixels, that the Control pane's least width gets. A pane that narrow gives the
   terminal fewer than SIDE_BY_SIDE_COLUMNS. */
var CONTROL_MIN_WIDTH = 375;

/* The Overview pane's least width, and the greatest it takes without a split, in CSS pixels. */
var OVERVIEW_MIN_WIDTH = 380;
var OVERVIEW_STANDARD_MAX_WIDTH = 500;
var OVERVIEW_ROOMY_STANDARD_MAX_WIDTH = 560;

/* The sessions list's width without a stored one, and its limits, in CSS pixels. */
var SESSIONS_WIDTH = 236;
var SESSIONS_ROOMY_WIDTH = 264;
var SESSIONS_MIN_WIDTH = 184;
var SESSIONS_MAX_WIDTH = 360;

/* How far one arrow key moves a divider, in CSS pixels, without and with Shift. */
var DIVIDER_STEP = 16;
var DIVIDER_LARGE_STEP = 80;

/* A split as it is stored: a decimal number with no sign, exponent or surrounding text. */
var PLAIN_DECIMAL = /^(\d+(\.\d+)?|\.\d+)$/;

var WHOLE_NUMBER = /^\d+$/;

/* How far, in CSS pixels, the visible viewport must be below the tallest one seen at the current
   window width for the on-screen keyboard to count as open: a keyboard is far taller, a browser's
   collapsing address bar is not. */
var KEYBOARD_MIN_HEIGHT = 120;

/* The visible viewport's height, in CSS pixels, below which the message box and the key row do not
   both fit in it: a small phone held sideways leaves less than one row of buttons above its
   keyboard. */
var SQUEEZED_HEIGHT = 120;

/* The visible viewport's height, in CSS pixels, that the bar, the message box, the key row
   and five rows of the terminal need together above an open on-screen keyboard. */
var LOW_WITH_KEYBOARD_HEIGHT = 220;

/* A visible viewport lower than this, in CSS pixels, has no room for a sheet's usual margins. */
var SHORT_SHEET_HEIGHT = 360;

/* A visible viewport lower and narrower than this, in CSS pixels, is a short upright screen: a
   small phone held upright above its keyboard. */
var SHORT_UPRIGHT_HEIGHT = 400;
var SHORT_UPRIGHT_WIDTH = 600;

/* How long, in milliseconds, the window's width and the visible viewport's height must stay the same
   to count as settled. It is shorter than the settleMs of terminal-size.ts, so that a bar that
   comes back when the keyboard is found closed restarts that wait, and the session is resized once
   and not twice. */
var KEYBOARD_SETTLE_MS = 150;

/* How long, in milliseconds, a sheet follows the visible viewport after the last thing the browser
   said of it. Safari on iOS moves the viewport up to some 300 ms after its last event, so two equal
   readings do not yet mean that it rests. */
var KEYBOARD_FOLLOW_MS = 1000;

/* Scroll positions are fractional, so a box this close to an end is at that end. */
var SCROLL_END_SLACK = 1;

/* What Chromium scrolls by: one line, in CSS pixels, and one page, as a share of what is seen. */
var SCROLL_LINE = 40;
var SCROLL_PAGE_SHARE = 0.875;

/* The units of `WheelEvent.deltaMode` besides pixels. */
var WHEEL_IN_LINES = 1;
var WHEEL_IN_PAGES = 2;

function finite(value: unknown): value is number {
  return typeof value === "number" && isFinite(value);
}

function measure(value: unknown): value is number {
  return finite(value) && value >= 0;
}

function hasMeasures<Name extends keyof Measures>(
  measures: ReadMeasures,
  names: Name[],
): measures is Pick<Measures, Name | "insets"> {
  return (
    !!measures &&
    names.every(function (name) {
      return measure(measures[name]);
    })
  );
}

function clampWidth(width: number, limits: Limits): number {
  return Math.min(Math.max(Math.round(width), limits.min), limits.max);
}

/* Side by side the safe areas must leave room for the least that a session is shown in: the sessions
   as a rail, the Overview with its handle and the Control view. While no rail or handle is measured,
   the window's width alone decides. Which panes are closed has no part in it, so that closing one
   never changes the arrangement. */
function arrangement(windowWidth: number, measures: ReadMeasures): Arrangement {
  if (windowWidth < DESK_MIN_WIDTH) return "phone";
  if (!hasMeasures(measures, ["handle", "rail"])) return "desk";
  const least =
    measures.rail +
    measures.handle +
    OVERVIEW_MIN_WIDTH +
    leastControlWidth(measures);
  return widthOfPanes(windowWidth, measures) >= least ? "desk" : "phone";
}

/* The fewest columns the page asks a session for. A terminal in a pane gives up columns as soon as
   they do not fit at its own text size, and is scaled down only under the fewest. */
function leastTerminalColumns(arrangement: Arrangement): number {
  return arrangement === "desk" ? PANE_MIN_COLUMNS : TerminalSize.MIN_COLUMNS;
}

function defaultSessionsWidth(windowWidth: number): number {
  return windowWidth >= ROOMY_WIDTH ? SESSIONS_ROOMY_WIDTH : SESSIONS_WIDTH;
}

/* The width of a terminal frame that shows SIDE_BY_SIDE_COLUMNS columns unscaled, or
   CONTROL_MIN_WIDTH while no cell is measured. */
function terminalMinWidth(measures: ReadMeasures): number {
  if (
    !hasMeasures(measures, ["frameSides", "cellWidth"]) ||
    measures.cellWidth === 0
  )
    return CONTROL_MIN_WIDTH;
  return (
    measures.frameSides + Math.round(SIDE_BY_SIDE_COLUMNS * measures.cellWidth)
  );
}

function leastControlWidth(measures: ReadMeasures): number {
  return Math.min(CONTROL_MIN_WIDTH, terminalMinWidth(measures));
}

/* The width all panes and rails share: the window's without the safe areas at its sides. */
function widthOfPanes(
  windowWidth: number,
  measures: Pick<Measures, "insets">,
): number {
  return windowWidth - (measures.insets ?? 0);
}

/* What the sessions pane and the Control pane share beside the narrowest Overview and the two
   handles. */
function besideOverview(
  windowWidth: number,
  measures: Pick<Measures, "handle" | "insets">,
): number {
  return (
    widthOfPanes(windowWidth, measures) -
    2 * measures.handle -
    OVERVIEW_MIN_WIDTH
  );
}

/* Whether the window has room for the three panes. It goes by the sessions list's default width, so
   that dragging a handle never closes a pane. */
function allPanesFit(windowWidth: number, measures: ReadMeasures): boolean {
  return (
    hasMeasures(measures, ["handle"]) &&
    besideOverview(windowWidth, measures) - defaultSessionsWidth(windowWidth) >=
      leastControlWidth(measures)
  );
}

/* The sessions list's width that a stored text holds, or null. */
function readSessionsWidth(text: string | null): number | null {
  if (typeof text !== "string" || !WHOLE_NUMBER.test(text)) return null;
  var width = Number(text);
  return Number.isSafeInteger(width) ? width : null;
}

function sessionsText(width: number): string {
  return String(Math.round(width));
}

/* The limits of the sessions list's width and its width without a stored one, or null when they
   cannot be worked out. `max` leaves the Overview its least width, and the Control view its own
   where that is a pane too (`controlPane`). */
function sessionsRoom(
  measures: ReadMeasures,
  windowWidth: number,
  controlPane: boolean,
): SessionsRoom | null {
  if (!hasMeasures(measures, ["handle"]) || !finite(windowWidth)) return null;
  var left =
    besideOverview(windowWidth, measures) -
    (controlPane ? leastControlWidth(measures) : 0);
  var max = Math.max(
    SESSIONS_MIN_WIDTH,
    Math.min(SESSIONS_MAX_WIDTH, Math.floor(left)),
  );
  return {
    min: SESSIONS_MIN_WIDTH,
    max: max,
    standard: Math.min(defaultSessionsWidth(windowWidth), max),
  };
}

/* The sessions list's width for `stored`, which may be null. As with the split, the limits hold the
   width only and what is stored stays. */
function sessionsWidth(stored: number | null, room: SessionsRoom): number {
  return stored === null ? room.standard : clampWidth(stored, room);
}

/* What a key pressed on the sessions list's divider does, as resizeKey() says it. */
function sessionsKey(
  event: DividerKey,
  width: number,
  room: Limits,
): DividerAction | null {
  return resizeKey(event, width, room);
}

/* What the sessions list's divider tells assistive technology, in CSS pixels. */
function sessionsValues(width: number, room: Limits): DividerValues {
  return {
    now: width,
    min: room.min,
    max: room.max,
    text: "Sessions list " + width + " pixels",
  };
}

/* The room the two halves have side by side, or null when it cannot be worked out. `sessions` is the
   width the sessions list is shown at, null where it is a rail, which has no handle. `span` is the
   width of the two halves together, without the divider, `min` and `max` are the limits of the
   Overview half, `max` leaving the Control view its least width, and `standard` is its width without
   a split: as wide as it gets while the terminal keeps SIDE_BY_SIDE_COLUMNS columns, up to a
   greatest of its own. */
function halves(
  measures: ReadMeasures,
  windowWidth: number,
  sessions: number | null,
): Halves | null {
  if (!hasMeasures(measures, ["handle", "rail"]) || !finite(windowWidth))
    return null;
  var beforeOverview =
    sessions === null ? measures.rail : sessions + measures.handle;
  var span =
    widthOfPanes(windowWidth, measures) - beforeOverview - measures.handle;
  var max = Math.max(
    OVERVIEW_MIN_WIDTH,
    Math.floor(span - leastControlWidth(measures)),
  );
  var standardMax =
    windowWidth >= ROOMY_WIDTH
      ? OVERVIEW_ROOMY_STANDARD_MAX_WIDTH
      : OVERVIEW_STANDARD_MAX_WIDTH;
  return {
    span: span,
    min: OVERVIEW_MIN_WIDTH,
    max: max,
    standard: clampWidth(span - terminalMinWidth(measures), {
      min: OVERVIEW_MIN_WIDTH,
      max: Math.min(standardMax, max),
    }),
  };
}

/* The split, the Overview half's share of `span`, that a stored text holds, or null. */
function readSplit(text: string | null): number | null {
  if (typeof text !== "string" || !PLAIN_DECIMAL.test(text)) return null;
  var split = Number(text);
  return split > 0 && split < 1 ? split : null;
}

/* The text to store for an Overview half `width` pixels wide. Four digits give every whole width
   back exactly in any window narrower than 10000 pixels. */
function splitText(width: number, halves: Halves): string {
  return (width / halves.span).toFixed(4);
}

function clampOverview(width: number, halves: Halves): number {
  return clampWidth(width, halves);
}

/* The Overview half's width under `split`, which may be null. The limits hold the width only: the
   split itself stays, and gives its own width again in a window with room for it. */
function overviewWidth(split: number | null, halves: Halves): number {
  if (split === null) return halves.standard;
  return clampOverview(split * halves.span, halves);
}

/* What a key pressed on a divider does to the part before it, `width` pixels wide: `{ width: w }`,
   `{ reset: true }` for going back to the default width, or null when the key is not the
   divider's. */
function resizeKey(
  event: DividerKey,
  width: number,
  limits: Limits,
): DividerAction | null {
  if (event.ctrlKey || event.altKey || event.metaKey) return null;
  var step = event.shiftKey ? DIVIDER_LARGE_STEP : DIVIDER_STEP;
  switch (event.key) {
    case "ArrowLeft":
      return { width: clampWidth(width - step, limits) };
    case "ArrowRight":
      return { width: clampWidth(width + step, limits) };
    case "Home":
      return { width: limits.min };
    case "End":
      return { width: limits.max };
    case "Enter":
      return { reset: true };
    default:
      return null;
  }
}

/* What a key pressed on the divider between the halves does to an Overview half `width` pixels
   wide, as resizeKey() says it. */
function dividerKey(
  event: DividerKey,
  width: number,
  halves: Halves,
): DividerAction | null {
  return resizeKey(event, width, halves);
}

/* What the divider tells assistive technology: its value and limits as whole percentages of `span`,
   and a text that also names the terminal's `columns` unless they are null. */
function separatorValues(
  width: number,
  halves: Halves,
  columns: number | null,
): DividerValues {
  function percent(pixels: number) {
    return Math.round((pixels / halves.span) * 100);
  }
  var now = percent(width);
  var text = "Reading view " + now + "%";
  if (columns !== null) text += ", terminal " + columns + " columns";
  return {
    now: now,
    min: percent(halves.min),
    max: percent(halves.max),
    text: text,
  };
}

/* Whether a stored text says that the user has closed a pane of the side-by-side layout. */
function readClosed(text: string | null): boolean {
  return text === "closed";
}

/* What to show. `view` is the view of the place the reader is at.
   Side by side the Overview is always there. Beside it a session with a terminal to reach, or a
   starting one (`starting`), has its Control view, or with `terminalClosed` the rail that opens it
   again; any other has neither. The sessions list is a rail once the user has closed it, and while
   an open Control view leaves it no room.
   One view at a time, what is closed has no effect, and a starting session has only the Control
   view. */
function views(input: ViewsInput): ShownViews {
  if (input.arrangement === "phone") {
    var chosen =
      input.starting || (input.state !== null && input.view === "control");
    return {
      overview: !chosen,
      control: chosen,
      controlRail: false,
      sessionsRail: false,
    };
  }
  var reachable = input.starting || input.state === "live";
  var control = reachable && !input.terminalClosed;
  return {
    overview: true,
    control: control,
    controlRail: reachable && input.terminalClosed,
    sessionsRail: input.sessionsClosed || (control && !input.fits),
  };
}

/* What opening or closing a pane changes of what is remembered as closed. Without room for all panes
   (`fits`) the sessions list opens in the place of the Control view, if the session has one to
   close (`controlReachable`). The other way round nothing is remembered of the list, which views()
   makes a rail for as long as the room is missing. */
function paneChange(input: PanePress): Partial<ClosedPanes> {
  if (input.pane === "control") return { terminalClosed: !input.open };
  if (input.open && !input.fits && input.controlReachable)
    return { sessionsClosed: false, terminalClosed: true };
  return { sessionsClosed: !input.open };
}

/* Whether the on-screen keyboard is open: only without a fine pointer, while a text field has the
   focus, and when the visible viewport is more than KEYBOARD_MIN_HEIGHT below `tallestHeight`, the
   tallest it has been at the current window width. */
function keyboardOpen(input: KeyboardHeights): boolean {
  return (
    input.finePointer !== true &&
    input.textFocused === true &&
    finite(input.visibleHeight) &&
    finite(input.tallestHeight) &&
    input.tallestHeight - input.visibleHeight > KEYBOARD_MIN_HEIGHT
  );
}

function withHeight(heights: Heights, width: number, height: number): Heights {
  var changed: Heights = Object.assign({}, heights);
  changed[width] = height;
  return changed;
}

function withoutHeight(heights: Heights, width: number): Heights {
  var changed: Heights = Object.assign({}, heights);
  delete changed[width];
  return changed;
}

/* Whether the visible viewport is as low as with the keyboard open, going by the heights `state`
   has for the window width. */
function openByHeights(state: Keyboard, input: KeyboardInput): boolean {
  var tallest = state.tallest[input.width];
  if (finite(tallest)) {
    return keyboardOpen({
      finePointer: input.finePointer,
      textFocused: input.textFocused,
      visibleHeight: input.visibleHeight,
      tallestHeight: tallest,
    });
  }
  var lowest = state.lowest[input.width];
  return (
    finite(lowest) &&
    finite(input.visibleHeight) &&
    input.visibleHeight - lowest <= KEYBOARD_MIN_HEIGHT
  );
}

/* Whether the on-screen keyboard is open, concluded from the heights of the visible viewport, as a
   phone has no event for it. `previous` is the state this returned last, or null at the start, and
   is not changed; `input` is {finePointer, textFocused, width, visibleHeight, settled}, `settled`
   being that neither the window's width nor the visible viewport's height has changed for
   KEYBOARD_SETTLE_MS.
   In the state, `open` is the answer, and `settledOpen` and `width` are the answer and the window
   width at the last settled moment. `tallest` has, by window width, the tallest height with the
   keyboard closed, and `lowest` the lowest with it open, for a width seen only that way.
   While a phone turns, the width and the height arrive separately and in either order, so a passing
   height may belong to the other orientation: heights are recorded only when settled, and until
   then a new width keeps the last settled answer. */
function nextKeyboard(
  previous: Keyboard | null,
  input: KeyboardInput,
): Keyboard {
  var before: Keyboard = previous || {
    open: false,
    settledOpen: false,
    width: null,
    tallest: {},
    lowest: {},
  };
  var focused = input.finePointer !== true && input.textFocused === true;
  if (input.settled !== true) return movingKeyboard(before, input, focused);
  return settledKeyboard(before, input, focused);
}

function movingKeyboard(
  before: Keyboard,
  input: KeyboardInput,
  focused: boolean,
): Keyboard {
  var open = false;
  if (focused) {
    open =
      input.width === before.width
        ? before.open || openByHeights(before, input)
        : before.settledOpen;
  }
  return {
    open: open,
    settledOpen: focused && before.settledOpen,
    width: before.width,
    tallest: before.tallest,
    lowest: before.lowest,
  };
}

function settledKeyboard(
  before: Keyboard,
  input: KeyboardInput,
  focused: boolean,
): Keyboard {
  var width = input.width;
  var height = input.visibleHeight;
  var tallestKnown = finite(before.tallest[width]);
  var lowestKnown = finite(before.lowest[width]);
  /* Without the focus this is still true at a width with only a lowest height while the keyboard
     slides away. */
  var low =
    tallestKnown || lowestKnown
      ? openByHeights(before, input)
      : focused && before.settledOpen;
  var tallest = before.tallest;
  var lowest = before.lowest;
  if (input.finePointer !== true && finite(width) && finite(height)) {
    if (!low) {
      tallest = withHeight(
        tallest,
        width,
        tallestKnown ? Math.max(tallest[width], height) : height,
      );
      lowest = withoutHeight(lowest, width);
    } else if (focused && !tallestKnown) {
      lowest = withHeight(
        lowest,
        width,
        lowestKnown ? Math.min(lowest[width], height) : height,
      );
    }
  }
  var open = focused && low;
  return {
    open: open,
    settledOpen: open,
    width: width,
    tallest: tallest,
    lowest: lowest,
  };
}

/* What the on-screen keyboard is open for, null while it is closed. Only the session's fields change
   what surrounds the terminal and the size it asks for. */
function keyboardUse(input: {
  open: boolean;
  sessionFocused: boolean;
}): KeyboardUse | null {
  if (!input.open) return null;
  return input.sessionFocused ? "session" : "page";
}

/* Whether the panes stand on a touch screen, whose on-screen keyboard takes from the height of all of
   them. */
function touchPanes(input: PointerAndPlace): boolean {
  return input.arrangement === "desk" && !input.finePointer;
}

/* Whether the page frame can follow the visible viewport. With a mouse the panes stand in the whole
   window. */
function frameFollows(input: PointerAndPlace): boolean {
  return input.arrangement === "phone" || touchPanes(input);
}

/* Whether the page frame is in use, that is whether it follows the visible viewport, or is at rest.
   Only the focus of a field that opens the keyboard (`fieldFocused`) brings it into use. It then
   stays so until the wait after the focus has left is over (`waitOver`), as the focus may be on its
   way to the next field and the keyboard still closing. */
function frameInUse(
  previous: boolean,
  input: { fieldFocused: boolean; waitOver: boolean },
): boolean {
  return input.fieldFocused || (previous && !input.waitOver);
}

/* Where the page frame stands in the window. In use it stands on the visible part, which
   ends above an on-screen keyboard and which the browser may have moved down. A pinch shows a part
   of the page larger, so the frame then keeps the size of the window. At rest it has no place of
   its own (null) and the style sheet gives it the whole window: iOS may go on reporting the visible
   part of an open keyboard after that has closed. `viewport` is null in a browser without a visual
   viewport. */
function framePlace(
  inUse: boolean,
  viewport: VisibleViewport | null,
  windowHeight: number,
): FramePlace | null {
  if (!inUse) return null;
  if (!viewport) return { top: 0, height: windowHeight };
  if (viewport.scale > 1) return { top: 0, height: null };
  return { top: viewport.offsetTop, height: viewport.height };
}

/* Where the compact Control view stands: as the page frame does, except that it fills the visible
   part of a pinched page too, in use and at rest. */
function compactPlace(
  inUse: boolean,
  viewport: VisibleViewport | null,
  windowHeight: number,
): FramePlace | null {
  if (viewport && viewport.scale > 1)
    return { top: viewport.offsetTop, height: viewport.height };
  return framePlace(inUse, viewport, windowHeight);
}

/* Where the visible viewport begins in the window while a sheet's field is typed in. Safari on iOS
   can report an `offsetTop` that is behind, or one left over from a keyboard that has closed. What
   it says of the document is right then, and the visible viewport never reaches past the window. */
function viewportTop(input: ViewportOffsets): number {
  const top = finite(input.pageTop)
    ? input.pageTop - input.scrollY
    : input.offsetTop;
  const furthest = Math.max(0, input.windowHeight - input.height);
  return Math.min(Math.max(0, top), furthest);
}

/* How far to scroll a pane that does not show a field and its label whole, so that they stand in
   its middle, or the field alone where the pane is too low for both. 0 where they are in sight. */
function scrollToField(pane: Span, field: Span, label: Span | null): number {
  const both = label
    ? {
        top: Math.min(field.top, label.top),
        bottom: Math.max(field.bottom, label.bottom),
      }
    : field;
  const room = pane.bottom - pane.top;
  const shown = both.bottom - both.top <= room ? both : field;
  const inSight =
    shown.top >= pane.top - SCROLL_END_SLACK &&
    shown.bottom <= pane.bottom + SCROLL_END_SLACK;
  if (inSight) return 0;
  return (shown.top + shown.bottom - pane.top - pane.bottom) / 2;
}

/* What is seen of a box of the window above an on-screen keyboard. `viewport` counts only while the
   frame is in use, see framePlace(), and not while the page is pinched. */
function seenBox(box: Box, inUse: boolean, viewport: SeenViewport | null): Box {
  const { left, width } = box;
  if (!inUse || !viewport || viewport.scale > 1)
    return { top: box.top, left, width, height: box.height };
  const top = Math.max(box.top, viewport.top);
  const bottom = Math.min(box.top + box.height, viewport.top + viewport.height);
  return { top, left, width, height: Math.max(0, bottom - top) };
}

/* Where a sheet over a pane stands: `box` is what is seen of the pane above the bar of the places,
   and `lowerEdge` is how far down the window the sheet covers the page. On a phone that is the end of
   the page frame, so that the bar is covered too.
   WebKit measures boxes from the visible viewport and other browsers from the window, so only what
   lies between the pane and the frame is taken from the measured boxes. */
function sheetPlace(input: SheetPlaceInput): SheetPlace {
  const { arrangement, pane, placesRoom, inUse, viewport } = input;
  /* Named one by one: a DOMRect has nothing of its own to spread. */
  const frame = {
    top: input.frameTop ?? input.frame.top,
    left: input.frame.left,
    width: input.frame.width,
    height: input.frame.height,
  };
  const { left, width } = pane;
  const top = pane.top - input.frame.top + frame.top;
  const bottom = Math.min(
    top + pane.height,
    frame.top + frame.height - placesRoom,
  );
  const box = seenBox(
    { top, left, width, height: bottom - top },
    inUse,
    viewport,
  );
  const covered =
    arrangement === "phone" ? seenBox(frame, inUse, viewport) : box;
  return { box, lowerEdge: covered.top + covered.height };
}

/* Whether the on-screen keyboard leaves so little that only the part being typed in fits. */
function squeezed(input: KeyboardRoom): boolean {
  return (
    input.keyboardOpen === true &&
    finite(input.visibleHeight) &&
    input.visibleHeight < SQUEEZED_HEIGHT
  );
}

/* Whether the on-screen keyboard leaves too little for the bar beside the inputs and the
   terminal. */
function lowWithKeyboard(input: KeyboardRoom): boolean {
  return (
    input.keyboardOpen === true &&
    finite(input.visibleHeight) &&
    input.visibleHeight < LOW_WITH_KEYBOARD_HEIGHT
  );
}

/* What a sheet whose field is typed in does about the little an on-screen keyboard leaves. Null:
   nothing. "short": it takes all that is seen, with its head on one line. "scrolling-foot": as
   "short", and its foot scrolls with what the sheet holds, as a fixed one would leave no room for
   that. */
function sheetRoom(visibleHeight: number): SheetRoom | null {
  if (!finite(visibleHeight) || visibleHeight >= SHORT_SHEET_HEIGHT)
    return null;
  return visibleHeight < LOW_WITH_KEYBOARD_HEIGHT ? "scrolling-foot" : "short";
}

/* Whether there is so little height and width that what lies over the terminal elsewhere stands
   in the flow, and the pending images are narrow. */
function shortUpright(input: { width: number; height: number }): boolean {
  return (
    input.height < SHORT_UPRIGHT_HEIGHT && input.width < SHORT_UPRIGHT_WIDTH
  );
}

/* The greatest height of the status line: what is seen of the Control view above the line's lower
   edge, so that a longer text scrolls inside the line and none starts out of sight. `viewTop` is
   the view's top edge, `covered` the lower edge of what lies over the top of the page (0 with
   nothing there), and `bottom` the line's lower edge, all as getBoundingClientRect() counts. */
function statusRoom(input: {
  viewTop: number;
  covered: number;
  bottom: number;
}): number {
  var top = Math.max(input.viewTop, input.covered, 0);
  return Math.max(0, Math.floor(input.bottom - top));
}

/* Which parts of the page show with a session on screen. `bar` says whether the bar heads the
   page, which it does in the `phone` arrangement.
   With a fine pointer there is no key row and the message box is one line that grows while
   focused or holding text; without one the Control view has a key row.
   Side by side the header, the terminal's frame and the message box are always there, `view` has
   no effect, and the key row shows only while the focus is in the Control pane
   (`controlFocused`), and goes with `low` and `squeezed` as in the compact view below. One view
   at a time the Overview has the header and no message box, and the Control view the message box
   and no header. Without a fine pointer that Control view is the compact one, whose parts stay
   while the on-screen keyboard is open, unless it leaves little: with `low` (lowWithKeyboard())
   the bar goes, and with `messageFocused` the key row too; with `squeezed` the part being typed in
   is all there is, which is the message box with `messageFocused` and the terminal otherwise.
   `frame` says whether the terminal's frame shows.
   `form` says how the start form opens: "over" the page, taking no room from anything, under
   the bar, where it is a page of its own, and while a terminal is on screen (`terminal`);
   "block", a part of the page, otherwise.
   A starting session (`starting`) has the parts of the Control view, without the message box. */
function controlParts(input: PartsInput): ControlParts {
  if (input.starting) {
    var parts = controlParts(
      Object.assign({}, input, {
        starting: false,
        view: "control",
        messageFocused: false,
      }),
    );
    parts.messageBox = false;
    return parts;
  }
  var messageGrows: ControlParts["messageGrows"] = input.finePointer
    ? "focus-or-text"
    : "focus";
  var squeezedOut = input.keyboardOpen && input.squeezed === true;
  var low = squeezedOut || (input.keyboardOpen && input.low === true);
  var keyRowFits = !squeezedOut && !(low && input.messageFocused === true);
  if (input.arrangement === "desk") {
    return {
      header: "full",
      bar: false,
      frame: true,
      keyRow: !input.finePointer && input.controlFocused === true && keyRowFits,
      messageBox: true,
      messageGrows: messageGrows,
      form: input.terminal ? "over" : "block",
    };
  }
  var control = input.view === "control";
  if (input.finePointer || !control) {
    return {
      header: control ? "none" : "full",
      bar: true,
      frame: true,
      keyRow: false,
      messageBox: control,
      messageGrows: messageGrows,
      form: "over",
    };
  }
  return {
    header: "none",
    bar: !low,
    frame: !(squeezedOut && input.messageFocused),
    keyRow: keyRowFits,
    messageBox: !squeezedOut || input.messageFocused === true,
    messageGrows: messageGrows,
    form: "over",
  };
}

/* Where the terminal stands, as the measures of TerminalSize.room() that depend on the layout:
   {viewportTop, viewportHeight, frameTop, below}. `input` holds, in CSS pixels, `visibleHeight`,
   the visible viewport's height; `scrollY`, how far what holds the Control view is scrolled; the
   boxes of the Control view (`view`) and of the terminal's frame (`frame`) as
   getBoundingClientRect() gives them; `inputsHeight`, the height of the message box and the key
   row together; `contentBottom`, the bottom of what the Control view holds, and `bottomGap`, the
   gap kept under that.
   The compact view fills the visible viewport, so its own box says where that is. The offset the
   browser reports for the viewport does not: with the keyboard open, Safari on iOS moves the
   visible viewport down the page and counts every box from there, so the offset would be counted
   twice. All that stands under the frame there is the inputs.
   A pane (`pane`) has a box of its own too, and in it the frame's place is the one with the pane
   scrolled to its top.
   Otherwise it is the frame's place in what holds the Control view, however far that is
   scrolled. */
function terminalPlace(input: PlaceInput): TerminalPlace {
  if (input.compact) {
    return {
      viewportTop: input.view.top,
      viewportHeight: input.view.height,
      frameTop: input.frame.top,
      below: input.inputsHeight,
    };
  }
  return {
    viewportTop: input.pane ? input.view.top : 0,
    viewportHeight: input.pane ? input.view.height : input.visibleHeight,
    frameTop: input.frame.top + input.scrollY,
    below: input.contentBottom - input.frame.bottom + input.bottomGap,
  };
}

/* The terminal's frame and the part of the terminal it shows. All heights are in CSS pixels on
   screen, after scaling: `room` is what the frame may take, `drawn` the height of the whole
   terminal and `cursorBottom` the lower edge of the cursor's row, from the terminal's top. `shift`
   is how far the terminal is moved up in a frame lower than itself, so that the cursor's row is
   the last one shown, but never past either end of the terminal. */
function terminalFrame(input: {
  room: number;
  drawn: number;
  cursorBottom: number;
}): {
  height: number;
  shift: number;
} {
  var height = Math.min(Math.ceil(input.drawn), input.room);
  var hidden = Math.max(0, input.drawn - height);
  return {
    height: height,
    shift: Math.min(Math.max(0, input.cursorBottom - height), hidden),
  };
}

/* The height of the message box's text field: `wanted`, what its text needs, as far as the
   terminal keeps the height `rows`, and never less than `line`, one line. `room` is the terminal's
   room and `taken` the height of the message box row. Both must be measured in the same state:
   what one gains the other loses, so their sum, and with it the result, does not depend on the
   height the field had when they were measured. */
function messageBoxHeight(input: {
  wanted: number;
  line: number;
  taken: number;
  room: number;
  rows: number;
}): number {
  var most = input.room + input.taken - input.rows;
  return Math.max(input.line, Math.min(input.wanted, most));
}

/* Where the row of pending images goes. "none": no row is shown. "room": it stands above the
   inputs and takes its height from the terminal. "over": it lies over the terminal's lower edge
   and takes none, in a compact view whose visible viewport holds no row besides what is there.
   `previous` is what this returned last, or null; `input` is {images, held, compact, width,
   height, above, inputs, row}: the count of images, the visible viewport's size, and the heights
   of what stands above the inputs (a terminal without any rows included), of the inputs without
   the row, and of the row with its gap. While `held`, the room the row takes changes only with the
   viewport: a row that took some stays, though empty, and one that took none goes over. */
function pendingRow(
  previous: PendingPlacement | null,
  input: PendingInput,
): PendingPlacement {
  var holding = input.held && !!previous;
  var keeps = holding && previous!.place === "room";
  var sameViewport =
    holding &&
    previous!.width === input.width &&
    previous!.height === input.height;
  var place: PendingPlacement["place"];
  if (!input.images && !keeps) place = "none";
  else if (sameViewport) place = keeps ? "room" : "over";
  else if (
    input.compact &&
    input.above + input.inputs + input.row > input.height
  )
    place = "over";
  else place = "room";
  return { place: place, width: input.width, height: input.height };
}

/* Whether one of the scrollable boxes, each with its scrollTop, clientHeight and scrollHeight, can
   still scroll the way `deltaY` points. */
function scrollsWithin(boxes: ScrollBox[], deltaY: number): boolean {
  if (!deltaY) return false;
  return boxes.some(function (box) {
    var remaining =
      deltaY < 0
        ? box.scrollTop
        : box.scrollHeight - box.clientHeight - box.scrollTop;
    return remaining > SCROLL_END_SLACK;
  });
}

/* The end of a document that a browser goes to for a key with a modifier: Ctrl with Home or End,
   and Cmd with an arrow. Null for any other chord, and without a modifier. */
function endChord(event: ScrollKey): "Home" | "End" | null {
  if (event.altKey || event.shiftKey || event.ctrlKey === event.metaKey)
    return null;
  if (event.metaKey) {
    if (event.key === "ArrowUp") return "Home";
    return event.key === "ArrowDown" ? "End" : null;
  }
  return event.key === "Home" || event.key === "End" ? event.key : null;
}

/* How far a key scrolls a box, as a browser scrolls a document by it; null for a key that does
   not scroll. `seen` is the height of the box that nothing floats over. */
function keyScroll(
  box: ScrollBox,
  event: ScrollKey,
  seen: number,
): number | null {
  var modified = event.ctrlKey || event.metaKey || event.altKey;
  if (event.shiftKey && event.key !== " ") return null;
  var page = seen * SCROLL_PAGE_SHARE;
  switch (modified ? endChord(event) : event.key) {
    case "ArrowUp":
      return -SCROLL_LINE;
    case "ArrowDown":
      return SCROLL_LINE;
    case "PageUp":
      return -page;
    case "PageDown":
      return page;
    case " ":
      return event.shiftKey ? -page : page;
    case "Home":
      return -box.scrollTop;
    case "End":
      return box.scrollHeight - box.clientHeight - box.scrollTop;
  }
  return null;
}

/* Whether a key presses the button that has the focus, so that it scrolls nothing. */
function pressesButton(event: Pick<ScrollKey, "key">): boolean {
  return event.key === " " || event.key === "Enter";
}

/* How far a turn of the wheel scrolls a box, in CSS pixels whatever unit the browser gives. */
function wheelScroll(box: ScrollBox, event: WheelTurn): number {
  if (event.deltaMode === WHEEL_IN_LINES) return event.deltaY * SCROLL_LINE;
  if (event.deltaMode === WHEEL_IN_PAGES)
    return event.deltaY * box.clientHeight;
  return event.deltaY;
}

/* The chord that moves the focus out of the terminal. It reads the physical key, so the keyboard
   layout does not matter. */
function leavesTerminal(event: ChordKey): boolean {
  return (
    !!event.altKey &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.shiftKey &&
    event.code === "Backquote"
  );
}

/* The rows of a list that are out of sight below `edge`, the lower edge of what is seen of it,
   and how many of those wait for the user. A row counts once more than half of it is below. */
function belowEdge(
  rows: ListedRow[],
  edge: number,
): { rows: number; waiting: number } {
  var below = rows.filter(function (row) {
    return (row.top + row.bottom) / 2 > edge;
  });
  return {
    rows: below.length,
    waiting: below.filter(function (row) {
      return row.waiting;
    }).length,
  };
}

export type {
  Measures,
  ReadMeasures,
  Limits,
  SessionsRoom,
  Halves,
  DividerKey,
  DividerAction,
  DividerValues,
  Arrangement,
  View,
  ViewsInput,
  ShownViews,
  ClosingPane,
  ClosedPanes,
  PanePress,
  KeyboardHeights,
  Keyboard,
  KeyboardInput,
  KeyboardUse,
  KeyboardRoom,
  SheetRoom,
  VisibleViewport,
  FramePlace,
  ViewportOffsets,
  SheetPlaceInput,
  SheetPlace,
  PartsInput,
  ControlParts,
  PlaceInput,
  TerminalPlace,
  PendingInput,
  PendingPlacement,
  ScrollBox,
  ScrollKey,
  WheelTurn,
  ChordKey,
  ListedRow,
};

export {
  SIDE_BY_SIDE_COLUMNS,
  PANE_MIN_COLUMNS,
  arrangement,
  leastTerminalColumns,
  leastControlWidth,
  allPanesFit,
  SESSIONS_MIN_WIDTH,
  SESSIONS_MAX_WIDTH,
  readSessionsWidth,
  sessionsText,
  sessionsRoom,
  sessionsWidth,
  sessionsKey,
  sessionsValues,
  halves,
  readSplit,
  splitText,
  overviewWidth,
  clampOverview,
  dividerKey,
  separatorValues,
  readClosed,
  views,
  paneChange,
  KEYBOARD_MIN_HEIGHT,
  KEYBOARD_SETTLE_MS,
  KEYBOARD_FOLLOW_MS,
  keyboardOpen,
  nextKeyboard,
  keyboardUse,
  touchPanes,
  frameFollows,
  frameInUse,
  framePlace,
  compactPlace,
  viewportTop,
  scrollToField,
  sheetPlace,
  SQUEEZED_HEIGHT,
  squeezed,
  LOW_WITH_KEYBOARD_HEIGHT,
  lowWithKeyboard,
  sheetRoom,
  shortUpright,
  statusRoom,
  controlParts,
  terminalPlace,
  terminalFrame,
  messageBoxHeight,
  pendingRow,
  belowEdge,
  scrollsWithin,
  endChord,
  keyScroll,
  pressesButton,
  wheelScroll,
  leavesTerminal,
};
