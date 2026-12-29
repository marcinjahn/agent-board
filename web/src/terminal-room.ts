/* The room the terminal has on the page, and its scale and place in it. */

import { controlBox } from "./components/control-view.tsx";
import { placesBarRoom } from "./components/places-bar.tsx";
import { setFrameHeight, terminalFrame } from "./components/terminal-frame.tsx";
import { visibleHeight } from "./on-screen-keyboard.ts";
import { scrollerOf } from "./place.ts";
import * as PageLayout from "./rules/page-layout.ts";
import * as TerminalSize from "./rules/terminal-size.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as TerminalStore from "./stores/terminal.ts";
import type { OpenTerminal } from "./stores/terminal.ts";
import { cellWidth } from "./terminal-look.ts";

const BOTTOM_GAP = 8;

/* The room PageLayout.terminalPlace() leaves the terminal. */
function terminalRoom(): TerminalSize.Extent | null {
  const frame = terminalFrame();
  const { view, live, input } = controlBox();
  const style = getComputedStyle(frame);
  const place = PageLayout.terminalPlace({
    compact: LayoutStore.compact.value,
    pane: LayoutStore.arrangement.value === "desk",
    visibleHeight: visibleHeight(),
    scrollY: scrollerOf(view).scrollTop,
    view: view.getBoundingClientRect(),
    frame: frame.getBoundingClientRect(),
    inputsHeight: input.getBoundingClientRect().height,
    contentBottom: live.getBoundingClientRect().bottom,
    bottomGap: Math.max(BOTTOM_GAP, placesBarRoom()),
  });
  return TerminalSize.room({
    width:
      frame.clientWidth -
      parseFloat(style.paddingLeft) -
      parseFloat(style.paddingRight),
    viewportTop: place.viewportTop,
    viewportHeight: place.viewportHeight,
    frameTop: place.frameTop,
    below: place.below,
    frameBorders: frame.offsetHeight - frame.clientHeight,
    framePadding:
      parseFloat(style.paddingTop) + parseFloat(style.paddingBottom),
  });
}

/* The element xterm.js draws the cells in. */
export function screenOf(open: OpenTerminal): HTMLElement {
  const screen = open.term.element?.querySelector<HTMLElement>(".xterm-screen");
  if (!screen) throw new Error("the terminal has no screen");
  return screen;
}

/* One cell of the terminal at scale 1, or null while it has no size. */
function terminalCell(
  { term }: OpenTerminal,
  screen: HTMLElement,
): TerminalSize.Extent | null {
  const width = cellWidth(
    term.options.fontSize ?? 0,
    term.options.fontFamily ?? "",
  );
  const height = screen.offsetHeight / term.rows;
  return width && height ? { width, height } : null;
}

/* The fewest columns the page asks for, scaled down where its room is narrower. */
function leastColumns(): number {
  return LayoutStore.arrangement.value === "desk"
    ? PageLayout.SIDE_BY_SIDE_COLUMNS
    : TerminalSize.MIN_COLUMNS;
}

/* The terminal size the page's room holds, or null. */
export function fittingSize(open: OpenTerminal): TerminalSize.Size | null {
  return TerminalSize.fit(
    terminalRoom(),
    terminalCell(open, screenOf(open)),
    leastColumns(),
  );
}

/* The room of the open terminal and the height of its fewest rows, null while either is unknown. */
export function leastRows(): { room: number; rows: number } | null {
  const open = TerminalStore.terminal.value;
  const room = open && terminalRoom();
  if (!open || !room) return null;
  const rows = TerminalSize.leastHeight(
    room,
    terminalCell(open, screenOf(open)),
    leastColumns(),
  );
  return rows ? { room: room.height, rows } : null;
}

/* The columns that fit the open terminal's room, null without a terminal. */
export function terminalColumns(): number | null {
  const open = TerminalStore.terminal.value;
  return (open && fittingSize(open)?.cols) ?? null;
}

/* The terminal keeps the session size and is scaled down to the room it has, but not below the
   height of the fewest rows the page asks for. offsetWidth and offsetHeight ignore the
   transform. Where the room is lower than that, a touch screen cuts the frame to the room, so that
   the message box and the key row stay in view; elsewhere the pane scrolls. */
export function rescaleTerminal(open: OpenTerminal): void {
  const rendered = open.term.element;
  const room = terminalRoom();
  if (!room || !rendered || !rendered.offsetWidth || !rendered.offsetHeight)
    return;
  const height = Math.max(
    room.height,
    (TerminalSize.MIN_ROWS * rendered.offsetHeight) / open.term.rows,
  );
  open.scale = Math.min(
    room.width / rendered.offsetWidth,
    height / rendered.offsetHeight,
    1,
  );
  open.frameRoom = LayoutStore.terminalGivesWay.value ? room.height : Infinity;
  placeTerminal(open);
}

/* Gives the frame its height, and moves the terminal up in a frame lower than itself so that
   the cursor's row shows. */
export function placeTerminal(open: OpenTerminal): void {
  const { term } = open;
  if (!term.element) return;
  const drawn = term.element.offsetHeight * open.scale;
  const buffer = term.buffer.active;
  const row = buffer.baseY + buffer.cursorY - buffer.viewportY;
  const shownRow = Math.max(0, Math.min(row, term.rows - 1));
  const frame = PageLayout.terminalFrame({
    room: open.frameRoom,
    drawn,
    cursorBottom: ((shownRow + 1) * drawn) / term.rows,
  });
  open.cut = frame.height < drawn;
  open.scaled.style.transform =
    (frame.shift ? `translateY(${-frame.shift}px) ` : "") +
    `scale(${open.scale})`;
  setFrameHeight(frame.height + "px");
}
