/* The page's side of the session size: how much terminal fits in the room the page has, and when
   an active page takes the size or gives the size up. An active page shows a session's Control
   view, its document is visible and its window has the focus. */

/* In CSS pixels. */
export type Extent = { width: number; height: number };

export type Measures = {
  width: number;
  viewportTop: number;
  viewportHeight: number;
  frameTop: number;
  below: number;
  frameBorders: number;
  framePadding: number;
};

export type Size = { cols: number; rows: number };

export type SizeFrame = { type: "fit"; cols: number; rows: number } | { type: "release" };

export type FollowerPage = {
  measure(): Size | null;
  current(): Size | null;
  send(frame: SizeFrame): boolean;
  mayHaveSettled?(): void;
};

export type Timer = ReturnType<typeof setTimeout> | number;

export type FollowerOptions = {
  visible?: boolean;
  focused?: boolean;
  settleMs?: number;
  blurMs?: number;
  focusHoldMs?: number;
  setTimeout?: (callback: () => void, ms: number) => Timer;
  clearTimeout?: (timer: Timer) => void;
};

var MIN_COLUMNS = 60;
var MIN_ROWS = 5;
var MAX_CELLS = 1000;

function positive(value: unknown): value is number {
  return typeof value === "number" && isFinite(value) && value > 0;
}

function finite(value: unknown): value is number {
  return typeof value === "number" && isFinite(value);
}

function nonNegative(value: unknown): value is number {
  return finite(value) && value >= 0;
}

/* The room the page has for the terminal, from `measures` in CSS pixels, all in one coordinate
   system: `width` is the frame's inner width; `viewportTop` and `viewportHeight` the visible
   viewport's top and height (the visible viewport is the browser window less the on-screen
   keyboard); `frameTop` the top of the frame's border box; `below` everything held under the
   frame down to the visible viewport's bottom edge, gaps included; `frameBorders` the frame's top
   plus bottom border and `framePadding` its vertical padding. A frame below the visible viewport
   has no room, which is 0 and not a minimum height. */
function room(measures: Measures | null | undefined): Extent | null {
  if (!measures) return null;
  var m = measures;
  if (
    !finite(m.viewportTop) ||
    !finite(m.frameTop) ||
    !positive(m.width) ||
    !positive(m.viewportHeight) ||
    !nonNegative(m.below) ||
    !nonNegative(m.frameBorders) ||
    !nonNegative(m.framePadding)
  ) {
    return null;
  }
  var height = Math.floor(
    m.viewportTop + m.viewportHeight - m.frameTop - m.below - m.frameBorders - m.framePadding,
  );
  return { width: m.width, height: Math.max(0, height) };
}

/* The largest column count whose drawn width, Math.round(cols * width), fits in `room`. */
function columnsWithin(room: number, width: number): number {
  var cols = Math.floor(room / width);
  while (Math.round((cols + 1) * width) <= room) cols++;
  while (cols > 0 && Math.round(cols * width) > room) cols--;
  return cols;
}

/* The columns `room` holds and the scale they are shown at, or null. `room` is the room the page
   has for the terminal and `cell` one cell at scale 1, both `{ width, height }` in CSS pixels.
   `cell.width` is the unrounded width of one character: the terminal draws
   Math.round(cols * width) pixels, so the columns that fit depend on that rounding and not on a
   width measured from a drawn terminal, which would differ with the column count. A room narrower
   than MIN_COLUMNS cells still gets MIN_COLUMNS columns, which the page shows scaled down from
   the width that is really drawn. */
function scaledColumns(
  room: Extent | null | undefined,
  cell: Extent | null | undefined,
): { cols: number; scale: number } | null {
  if (!room || !cell) return null;
  if (!positive(room.width) || !nonNegative(room.height)) return null;
  if (!positive(cell.width) || !positive(cell.height)) return null;
  var cols = columnsWithin(room.width, cell.width);
  var scale = 1;
  if (cols < MIN_COLUMNS) {
    cols = MIN_COLUMNS;
    scale = room.width / Math.round(MIN_COLUMNS * cell.width);
  }
  return { cols: Math.min(cols, MAX_CELLS), scale: scale };
}

/* The terminal size for `room`, both arguments as scaledColumns() takes them; the rows are
   counted at the scale the terminal is shown at. */
function fit(room: Extent | null | undefined, cell: Extent | null | undefined): Size | null {
  var columns = scaledColumns(room, cell);
  if (!columns) return null;
  var rows = Math.floor(room!.height / (cell!.height * columns.scale));
  return {
    cols: columns.cols,
    rows: Math.min(Math.max(rows, MIN_ROWS), MAX_CELLS),
  };
}

/* The height in CSS pixels on screen of the fewest rows fit() gives, at the scale it uses for
   `room` and `cell`, or null for what fit() refuses. */
function leastHeight(
  room: Extent | null | undefined,
  cell: Extent | null | undefined,
): number | null {
  var columns = scaledColumns(room, cell);
  return columns && MIN_ROWS * cell!.height * columns.scale;
}

function sameSize(a: Size | null, b: Size | null): boolean {
  return !!a && !!b && a.cols === b.cols && a.rows === b.rows;
}

/* `page.measure()` is the size the page's room holds, or null; `page.current()` the size the
   terminal has now; `page.send(frame)` sends a frame and says whether it was sent.
   `page.mayHaveSettled()`, which may be left out, is called after a timer, an adjustment or a wait
   that kept isSettled() from being true has ended. The first request after a catch-up waits until
   the room has not changed for settleMs, so a page whose layout is still moving asks for the size
   once. */
class Follower {
  /* Null only once the follower is closed. */
  page: FollowerPage | null;
  settleMs: number;
  blurMs: number;
  focusHoldMs: number;
  setTimer: (callback: () => void, ms: number) => Timer;
  clearTimer: (timer: Timer) => void;
  isVisible: boolean;
  hasFocus: boolean;
  isConnected: boolean;
  caughtUp: boolean;
  catchingUp: boolean;
  isResponder: boolean;
  asked: Size | null;
  underWay: Size | null;
  corrected: boolean;
  firstRequestPending: boolean;
  adjusting: boolean;
  requestHeldBack: boolean;
  blurTimer: Timer | null;
  holdTimer: Timer | null;
  shownTimer: Timer | null;
  settleTimer: Timer | null;
  closed: boolean;

  constructor(page: FollowerPage, options?: FollowerOptions) {
    options = options || {};
    this.page = page;
    this.settleMs = options.settleMs === undefined ? 250 : options.settleMs;
    this.blurMs = options.blurMs === undefined ? 1000 : options.blurMs;
    this.focusHoldMs = options.focusHoldMs === undefined ? 300 : options.focusHoldMs;
    this.setTimer =
      options.setTimeout ||
      function (callback, ms) {
        return setTimeout(callback, ms);
      };
    this.clearTimer =
      options.clearTimeout ||
      function (timer) {
        clearTimeout(timer);
      };
    this.isVisible = !!options.visible;
    this.hasFocus = !!options.focused;
    this.isConnected = false;
    /* Set once the first catch-up of the connection has ended; nothing is taken before. */
    this.caughtUp = false;
    this.catchingUp = false;
    this.isResponder = false;
    /* The size this page has asked for and not been answered about yet, or null. */
    this.asked = null;
    /* The size last asked for until the terminal has it. It outlasts `asked`, which ends with any
       responder frame: the one that answers comes before the size, and one for another page's
       earlier request may come before both. Other sizes may come first, from this page's earlier
       requests. */
    this.underWay = null;
    /* Whether the page has asked anew because the room had changed before its request was answered.
       It does so once until the room changes again or the page is used, so a room that depends on
       the terminal's size cannot keep it asking. */
    this.corrected = false;
    /* Set while a pending settle is to ask even when the page is not the responder: from the end of
       a catch-up, for the first request, and from the cut of an adjustment that held a request
       back. */
    this.firstRequestPending = false;
    /* Whether the user is moving the divider now, and whether a request was held back meanwhile. */
    this.adjusting = false;
    this.requestHeldBack = false;
    this.blurTimer = null;
    this.holdTimer = null;
    /* Pending for focusHoldMs after the page's tab is shown again; a focus arriving meanwhile is
       the user choosing the page. */
    this.shownTimer = null;
    this.settleTimer = null;
    this.closed = false;
  }

  active() {
    return !this.closed && this.isVisible && this.hasFocus;
  }

  /* Whether the terminal has the size it is going to keep unless the user or another page does
     something: nothing is pending that may ask for a size or give it up, and no request is
     unanswered. The answer that makes a page the responder comes before the size itself, so a
     responder is settled only once the terminal has the size its room holds. */
  isSettled() {
    if (this.closed || !this.isConnected || !this.caughtUp || this.catchingUp) return false;
    if (this.settleTimer !== null || this.firstRequestPending) return false;
    if (this.holdTimer !== null || this.blurTimer !== null) return false;
    if (this.adjusting || this.asked) return false;
    if (!this.isResponder) return true;
    var size = this.page!.measure();
    return !size || sameSize(size, this.page!.current());
  }

  /* Called last in whatever ends something isSettled() waits for, once any request that follows
     from it has been made. */
  mayHaveSettled() {
    if (this.page!.mayHaveSettled) this.page!.mayHaveSettled();
  }

  connected() {
    if (this.closed) return;
    this.isConnected = true;
    this.caughtUp = false;
    this.catchingUp = false;
    this.isResponder = false;
    this.asked = null;
    this.underWay = null;
    this.requestHeldBack = false;
  }

  disconnected() {
    if (this.closed) return;
    this.isConnected = false;
    this.caughtUp = false;
    this.catchingUp = false;
    this.isResponder = false;
    this.asked = null;
    this.underWay = null;
    this.requestHeldBack = false;
    this.firstRequestPending = false;
    this.cancelSettle();
  }

  resetApplied() {
    if (this.closed) return;
    this.catchingUp = true;
  }

  /* A responder frame outside a catch-up comes from someone else changing the size or the size
     owner, or answers this page's own request; either way the page does not ask in answer, so two
     active pages cannot keep taking the size from each other. No size follows when the session had
     the one asked for already, so a page that becomes the responder with the terminal at that size
     looks at its room here. */
  responderApplied(isResponder: boolean) {
    if (this.closed) return;
    this.isResponder = isResponder;
    this.asked = null;
    if (!this.catchingUp) {
      if (isResponder && sameSize(this.underWay, this.page!.current())) this.correct();
      return;
    }
    this.underWay = null;
    this.catchingUp = false;
    this.caughtUp = true;
    this.firstRequestPending = true;
    this.startSettle();
  }

  /* The terminal has taken a size the session sent. A page that was the responder already when it
     asked gets no other answer. */
  sizeApplied() {
    if (this.closed || !this.isResponder) return;
    var size = this.page!.current();
    if (sameSize(this.asked, size)) this.asked = null;
    if (sameSize(this.underWay, size)) this.correct();
  }

  /* The terminal has the size this page asked for. When the room has changed meanwhile, the page
     asks for what it holds now: while the terminal still had that size there was nothing to ask
     for. */
  correct() {
    this.underWay = null;
    if (this.corrected || this.catchingUp || this.settleTimer !== null || !this.active()) return;
    var held = this.page!.measure();
    if (!held || sameSize(held, this.page!.current())) return;
    this.corrected = true;
    this.take();
  }

  visible(isVisible: boolean) {
    if (this.closed) return;
    var wasShown = isVisible && !this.isVisible;
    var wasActive = this.active();
    this.isVisible = isVisible;
    if (wasShown) this.startShown();
    else if (!isVisible) this.cancelShown();
    this.changed(wasActive);
    this.mayHaveSettled();
  }

  /* A loss of focus is waited out for blurMs: a short one (a menu, a dialog, a click into another
     window and back) should not hand the size to another viewer and take it back. A focus that
     comes back after a counted loss takes the size only once held for focusHoldMs, so a window
     passed through on the way to another does not take the size from another viewer. A focus
     arriving right after the page's tab is shown again is the user choosing the page, and takes the
     size at once. */
  focused(hasFocus: boolean) {
    if (this.closed) return;
    var self = this;
    if (hasFocus) {
      this.cancelBlur();
      if (!this.hasFocus && this.shownTimer !== null) {
        this.cancelShown();
        this.cancelHold();
        var wasActive = this.active();
        this.hasFocus = true;
        this.changed(wasActive);
        this.mayHaveSettled();
        return;
      }
      if (this.hasFocus) this.mayHaveSettled();
      if (this.hasFocus || this.holdTimer !== null) return;
      this.holdTimer = this.setTimer(function () {
        self.holdTimer = null;
        var wasActive = self.active();
        self.hasFocus = true;
        self.changed(wasActive);
        self.mayHaveSettled();
      }, this.focusHoldMs);
      return;
    }
    this.cancelHold();
    this.cancelShown();
    if (!this.hasFocus) this.mayHaveSettled();
    if (!this.hasFocus || this.blurTimer !== null) return;
    this.blurTimer = this.setTimer(function () {
      self.blurTimer = null;
      var wasActive = self.active();
      self.hasFocus = false;
      self.changed(wasActive);
      self.mayHaveSettled();
    }, this.blurMs);
  }

  roomChanged() {
    if (this.closed) return;
    this.corrected = false;
    this.startSettle();
  }

  /* A click or a key proves the window has the focus, so it takes the size at once and ends a
     pending wait for a lost focus. */
  used() {
    if (this.closed) return;
    this.cancelBlur();
    this.cancelHold();
    this.hasFocus = true;
    this.corrected = false;
    if (this.active()) this.take();
    this.mayHaveSettled();
  }

  /* An adjustment is one drag of the divider, one run of its key presses or one reset. No size is
     asked for while it lasts, and at most one at its end. It outlives a reconnection. */
  adjustmentStarted() {
    if (this.closed || this.adjusting) return;
    this.adjusting = true;
    this.requestHeldBack = false;
  }

  adjustmentEnded(widthChanged: boolean) {
    if (!this.adjusting) return;
    var due = widthChanged || this.requestHeldBack;
    this.stopAdjusting();
    if (due && this.active()) this.take();
    this.mayHaveSettled();
  }

  /* The end of an adjustment because the divider goes. The room is about to be another one, so a
     request held back is left to the settle. */
  adjustmentCut() {
    if (!this.adjusting) return;
    var due = this.requestHeldBack;
    this.stopAdjusting();
    if (!due) {
      this.mayHaveSettled();
      return;
    }
    this.firstRequestPending = true;
    this.startSettle();
  }

  stopAdjusting() {
    this.adjusting = false;
    this.requestHeldBack = false;
  }

  close() {
    if (this.closed) return;
    this.giveUp();
    this.cancelBlur();
    this.cancelHold();
    this.cancelShown();
    this.cancelSettle();
    this.stopAdjusting();
    this.firstRequestPending = false;
    this.closed = true;
    this.page = null;
  }

  changed(wasActive: boolean) {
    var isActive = this.active();
    if (isActive && !wasActive && !this.firstRequestPending) this.take();
    else if (!isActive && wasActive) this.giveUp();
  }

  /* Unless firstRequestPending is set, a settled room is asked for only by the responder: another
     page holding the size keeps it until this page is used or becomes active. */
  startSettle() {
    this.cancelSettle();
    var self = this;
    this.settleTimer = this.setTimer(function () {
      self.settleTimer = null;
      var first = self.firstRequestPending;
      self.firstRequestPending = false;
      if (self.active() && (first || self.isResponder)) self.take();
      self.mayHaveSettled();
    }, this.settleMs);
  }

  /* Every size request is made here, so holding them back during an adjustment here covers whatever
     asks for one. A request is held back only on a connected and caught-up page. */
  take() {
    if (!this.isConnected || !this.caughtUp) return;
    if (this.adjusting) {
      this.requestHeldBack = true;
      return;
    }
    var size = this.page!.measure();
    if (!size) return;
    if (this.isResponder && sameSize(size, this.page!.current())) return;
    if (sameSize(size, this.asked)) return;
    var sent = this.page!.send({
      type: "fit",
      cols: size.cols,
      rows: size.rows,
    });
    if (!sent) return;
    this.asked = { cols: size.cols, rows: size.rows };
    this.underWay = this.asked;
  }

  giveUp() {
    this.underWay = null;
    if (!this.isResponder && !this.asked) return;
    if (this.isConnected) this.page!.send({ type: "release" });
    this.isResponder = false;
    this.asked = null;
  }

  cancelBlur() {
    if (this.blurTimer === null) return;
    this.clearTimer(this.blurTimer);
    this.blurTimer = null;
  }

  cancelHold() {
    if (this.holdTimer === null) return;
    this.clearTimer(this.holdTimer);
    this.holdTimer = null;
  }

  startShown() {
    var self = this;
    this.cancelShown();
    this.shownTimer = this.setTimer(function () {
      self.shownTimer = null;
    }, this.focusHoldMs);
  }

  cancelShown() {
    if (this.shownTimer === null) return;
    this.clearTimer(this.shownTimer);
    this.shownTimer = null;
  }

  cancelSettle() {
    if (this.settleTimer === null) return;
    this.clearTimer(this.settleTimer);
    this.settleTimer = null;
  }
}

export {
  MIN_COLUMNS,
  room,
  fit,
  leastHeight,
  Follower,
};
