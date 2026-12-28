/* The page's side of the session size: how much terminal fits in the room the page has, and when
   an active page takes the size or gives the size up. An active page shows a session's Control
   view, its document is visible and its window has the focus. */

import type { TerminalMessage } from "../payloads.ts";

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

export type Want = "take" | "keep" | "release";

export type SizeFrame =
  | { type: "wantSize"; want: Want; seq: number; cols: number; rows: number }
  | { type: "fit"; cols: number; rows: number }
  | { type: "release" };

export type SizeFact = Omit<
  Extract<TerminalMessage, { type: "sizeFact" }>,
  "type"
>;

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
    m.viewportTop +
      m.viewportHeight -
      m.frameTop -
      m.below -
      m.frameBorders -
      m.framePadding,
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
   than `leastColumns` cells still gets that many columns, which the page shows scaled down from
   the width that is really drawn. */
function scaledColumns(
  room: Extent | null | undefined,
  cell: Extent | null | undefined,
  leastColumns: number,
): { cols: number; scale: number } | null {
  if (!room || !cell) return null;
  if (!positive(room.width) || !nonNegative(room.height)) return null;
  if (!positive(cell.width) || !positive(cell.height)) return null;
  var cols = columnsWithin(room.width, cell.width);
  var scale = 1;
  if (cols < leastColumns) {
    cols = leastColumns;
    scale = room.width / Math.round(leastColumns * cell.width);
  }
  return { cols: Math.min(cols, MAX_CELLS), scale: scale };
}

/* The terminal size for `room`, all arguments as scaledColumns() takes them; the rows are
   counted at the scale the terminal is shown at. */
function fit(
  room: Extent | null | undefined,
  cell: Extent | null | undefined,
  leastColumns: number = MIN_COLUMNS,
): Size | null {
  var columns = scaledColumns(room, cell, leastColumns);
  if (!columns) return null;
  var rows = Math.floor(room!.height / (cell!.height * columns.scale));
  return {
    cols: columns.cols,
    rows: Math.min(Math.max(rows, MIN_ROWS), MAX_CELLS),
  };
}

/* The height in CSS pixels on screen of the fewest rows fit() gives, at the scale it uses for
   the same arguments, or null for what fit() refuses. */
function leastHeight(
  room: Extent | null | undefined,
  cell: Extent | null | undefined,
  leastColumns: number = MIN_COLUMNS,
): number | null {
  var columns = scaledColumns(room, cell, leastColumns);
  return columns && MIN_ROWS * cell!.height * columns.scale;
}

function sameSize(a: Size | null, b: Size | null): boolean {
  return !!a && !!b && a.cols === b.cols && a.rows === b.rows;
}

/* `page.measure()` is the size the page's room holds, or null; `page.current()` the size the
   terminal has now; `page.send(frame)` sends a frame and says whether it was sent.
   `page.mayHaveSettled()`, which may be left out, is called after a fact, or after a timer, an
   adjustment or a wait that kept isSettled() from being true has ended.

   The page says what it wants and believes what the server tells it in a fact. A server that knows
   no facts is asked with `fit` and `release` instead: the first fact of a connection comes before
   its first catch-up ends, and the page asks for nothing before that. */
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
  catchingUp: boolean;
  isResponder: boolean;
  fact: SizeFact | null;
  seq: number;
  asked: { want: Want; size: Size } | null;
  firstRequestDue: boolean;
  fitUnderWay: Size | null;
  fitUnanswered: boolean;
  adjusting: boolean;
  heldBack: "take" | "keep" | null;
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
    this.focusHoldMs =
      options.focusHoldMs === undefined ? 300 : options.focusHoldMs;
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
    this.catchingUp = false;
    /* Decides about the size only while the connection has brought no fact. */
    this.isResponder = false;
    /* The latest fact of this connection, or null. */
    this.fact = null;
    /* The number of the latest wantSize of this connection. */
    this.seq = 0;
    /* What the page last wanted since the latest catch-up, or null. */
    this.asked = null;
    /* Set while a pending settle is to take the size whoever owns it: from the end of a catch-up,
       and from the cut of an adjustment that held a take back. */
    this.firstRequestDue = false;
    /* The size of the latest `fit` until the terminal has it, and whether no frame has come since
       that may be its answer. The answer comes before the size, and a frame about another page's
       earlier request may come before both. */
    this.fitUnderWay = null;
    this.fitUnanswered = false;
    /* Whether the user is moving the divider now, and what the page would have asked meanwhile. */
    this.adjusting = false;
    this.heldBack = null;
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
     something: nothing is pending that may ask for a size or give it up, the latest request is
     answered, and the terminal shows the size the page was told. Without facts nothing names the
     request an answer is for, so there the owner and the size alone decide. */
  isSettled() {
    if (this.closed || !this.isConnected || this.catchingUp) return false;
    if (
      this.settleTimer !== null ||
      this.holdTimer !== null ||
      this.blurTimer !== null
    )
      return false;
    if (this.adjusting) return false;
    var current = this.page!.current();
    if (this.fact && !(this.isAnswered() && sameSize(this.fact, current)))
      return false;
    if (!this.isOwner()) return true;
    var size = this.page!.measure();
    return !size || sameSize(size, current);
  }

  /* Called last in whatever ends something isSettled() waits for, once any request that follows
     from it has been made. */
  mayHaveSettled() {
    if (this.page!.mayHaveSettled) this.page!.mayHaveSettled();
  }

  connected() {
    if (this.closed) return;
    this.forgetConnection();
    this.isConnected = true;
    this.catchingUp = true;
  }

  disconnected() {
    if (this.closed) return;
    this.forgetConnection();
    this.cancelSettle();
  }

  forgetConnection() {
    this.isConnected = false;
    this.catchingUp = false;
    this.isResponder = false;
    this.fact = null;
    this.seq = 0;
    this.asked = null;
    this.fitUnderWay = null;
    this.fitUnanswered = false;
    this.firstRequestDue = false;
    this.heldBack = null;
  }

  resetApplied() {
    if (this.closed) return;
    this.catchingUp = true;
    this.asked = null;
    this.fitUnderWay = null;
    this.fitUnanswered = false;
    this.cancelSettle();
  }

  /* A responder frame ends a catch-up. The first request after it waits until the room has not
     changed for settleMs, so a page whose layout is still moving asks for the size once. */
  responderApplied(isResponder: boolean) {
    if (this.closed) return;
    this.isResponder = isResponder;
    this.fitUnanswered = false;
    if (!this.catchingUp) {
      this.endFit();
      return;
    }
    this.catchingUp = false;
    this.firstRequestDue = true;
    this.startSettle();
  }

  /* The terminal has taken a size the session sent. */
  sizeApplied() {
    if (!this.closed) this.endFit();
  }

  /* The terminal may have the size of the latest `fit`. When the page has wanted another one since
     and did not send it, as it was not the owner then, it asks for that now. */
  endFit() {
    if (!this.isResponder || !sameSize(this.fitUnderWay, this.page!.current()))
      return;
    var wantsAnother = !sameSize(
      this.asked && this.asked.size,
      this.fitUnderWay,
    );
    this.fitUnderWay = null;
    this.fitUnanswered = false;
    if (wantsAnother && this.active() && this.settleTimer === null) this.keep();
  }

  factApplied(fact: SizeFact) {
    if (this.closed) return;
    if (this.fact && fact.generation < this.fact.generation) return;
    this.fact = fact;
    this.mayHaveSettled();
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
    this.startSettle();
  }

  /* A click or a key proves the window has the focus, so it takes the size at once and ends a
     pending wait for a lost focus. */
  used() {
    if (this.closed) return;
    this.cancelBlur();
    this.cancelHold();
    this.hasFocus = true;
    if (this.active()) this.take();
    this.mayHaveSettled();
  }

  /* An adjustment is one drag of the divider, one run of its key presses or one reset. No size is
     asked for while it lasts, and at most one at its end. It outlives a reconnection. */
  adjustmentStarted() {
    if (this.closed || this.adjusting) return;
    this.adjusting = true;
    this.heldBack = null;
  }

  adjustmentEnded(widthChanged: boolean) {
    if (!this.adjusting) return;
    var due = widthChanged ? "take" : this.heldBack;
    this.stopAdjusting();
    if (this.active()) {
      if (due === "take") this.take();
      else if (due === "keep") this.keep();
    }
    this.mayHaveSettled();
  }

  /* The end of an adjustment because the divider goes. The room is about to be another one, so a
     request held back is left to the settle. */
  adjustmentCut() {
    if (!this.adjusting) return;
    var due = this.heldBack;
    this.stopAdjusting();
    if (!due) {
      this.mayHaveSettled();
      return;
    }
    if (due === "take") this.firstRequestDue = true;
    this.startSettle();
  }

  stopAdjusting() {
    this.adjusting = false;
    this.heldBack = null;
  }

  close() {
    if (this.closed) return;
    this.release();
    this.cancelBlur();
    this.cancelHold();
    this.cancelShown();
    this.cancelSettle();
    this.stopAdjusting();
    this.closed = true;
    this.page = null;
  }

  changed(wasActive: boolean) {
    var isActive = this.active();
    if (isActive === wasActive || (this.firstRequestDue && !this.asked)) return;
    if (!isActive) this.release();
    else if (!this.firstRequestDue) this.take();
  }

  /* A changed room is not a reason to take the size: another page holding it keeps it until this
     page is used or becomes active. */
  startSettle() {
    this.cancelSettle();
    if (!this.isConnected || this.catchingUp) return;
    var self = this;
    this.settleTimer = this.setTimer(function () {
      self.settleTimer = null;
      var first = self.firstRequestDue || !self.asked;
      self.firstRequestDue = false;
      if (self.active()) {
        if (first) self.take();
        else self.keep();
      } else if (!self.asked) self.release();
      self.mayHaveSettled();
    }, this.settleMs);
  }

  take() {
    if (!this.isConnected || this.catchingUp) return;
    if (this.adjusting) {
      this.heldBack = "take";
      return;
    }
    var size = this.page!.measure();
    if (!size) return;
    if (this.fact && this.asked && sameSize(this.asked.size, size)) {
      if (!this.isAnswered() && this.asked.want === "take") return;
      if (
        this.isAnswered() &&
        this.isOwner() &&
        sameSize(this.ownedSize(), size)
      )
        return;
    }
    this.ask("take", size);
  }

  keep() {
    if (this.adjusting) {
      if (!this.heldBack) this.heldBack = "keep";
      return;
    }
    var size = this.page!.measure();
    if (!size || (this.fact && this.asked && sameSize(this.asked.size, size)))
      return;
    this.ask("keep", size);
  }

  release() {
    if (!this.isConnected || this.catchingUp) return;
    var size = this.page!.measure() || this.page!.current();
    if (size) this.ask("release", size);
  }

  ask(want: Want, size: Size) {
    if (!(this.fact ? this.sendWant(want, size) : this.sendOld(want, size)))
      return;
    this.asked = { want: want, size: { cols: size.cols, rows: size.rows } };
  }

  sendWant(want: Want, size: Size): boolean {
    var frame: SizeFrame = {
      type: "wantSize",
      want: want,
      seq: this.seq + 1,
      cols: size.cols,
      rows: size.rows,
    };
    if (!this.page!.send(frame)) return false;
    this.seq = frame.seq;
    return true;
  }

  /* The same request for a server that knows no facts. True also when such a server need not be
     told. */
  sendOld(want: Want, size: Size): boolean {
    if (want === "release") {
      var hasClaim = this.isResponder || this.fitUnanswered;
      if (hasClaim && !this.page!.send({ type: "release" })) return false;
      this.isResponder = false;
      this.fitUnderWay = null;
      this.fitUnanswered = false;
      return true;
    }
    if (want === "keep" && !this.isResponder) return true;
    if (this.isResponder && sameSize(size, this.page!.current())) return true;
    if (this.fitUnanswered && sameSize(size, this.fitUnderWay)) return true;
    if (!this.page!.send({ type: "fit", cols: size.cols, rows: size.rows }))
      return false;
    this.fitUnderWay = { cols: size.cols, rows: size.rows };
    this.fitUnanswered = true;
    return true;
  }

  isAnswered(): boolean {
    return this.fact ? this.fact.answered >= this.seq : !this.fitUnanswered;
  }

  isOwner(): boolean {
    return this.fact ? this.fact.owner === "you" : this.isResponder;
  }

  ownedSize(): Size | null {
    return this.fact || this.page!.current();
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

export { MIN_COLUMNS, MIN_ROWS, room, fit, leastHeight, Follower };
