/* The finger and the mouse on the scaled terminal. */

import * as TerminalStore from "./stores/terminal.ts";
import type { OpenTerminal } from "./stores/terminal.ts";
import { screenOf } from "./terminal-room.ts";

const TAP_SLOP = 10;

const POINTER_EVENTS = [
  "mousedown",
  "mouseup",
  "mousemove",
  "click",
  "dblclick",
  "auxclick",
  "contextmenu",
  "wheel",
] as const;

/* `WheelEvent` takes these too where the browser has them, which the DOM's types leave out. */
type LegacyWheelInit = WheelEventInit & { wheelDeltaX?: number; wheelDeltaY?: number };
type LegacyWheelEvent = WheelEvent & { wheelDeltaX?: number; wheelDeltaY?: number };

/* A finger dragged over the terminal becomes one line-mode wheel event on its screen per row of
   travel, which xterm.js scrolls by or reports to the program, as it does a mouse wheel: a
   program that reports the mouse gets one wheel report per row. The terminal is scaled, so the
   finger's distance is counted in the terminal's own pixels. xterm.js's own touch handling
   would scroll a second time, at the wrong cell when scaled, and cancels the touch, so a tap
   would give no click; the touch events therefore stop at the frame. */
export function startTerminalTouch(event: TouchEvent): void {
  event.stopPropagation();
  const [finger] = event.touches;
  TerminalStore.touch.value =
    finger && event.touches.length === 1
      ? { x: finger.clientX, y: finger.clientY, pending: 0, travelled: 0 }
      : null;
}

export function moveTerminalTouch(event: TouchEvent): void {
  event.stopPropagation();
  const open = TerminalStore.terminal.value;
  const drag = TerminalStore.touch.value;
  const [finger] = event.touches;
  if (!open || !drag || !finger || event.touches.length !== 1) {
    TerminalStore.touch.value = null;
    return;
  }
  const up = drag.y - finger.clientY;
  const across = drag.x - finger.clientX;
  drag.x = finger.clientX;
  drag.y = finger.clientY;
  drag.travelled += Math.abs(up) + Math.abs(across);
  if (Math.abs(up) < Math.abs(across)) return;
  event.preventDefault();
  drag.pending += up / open.scale;
  const screen = screenOf(open);
  const point = unscaledPoint(open, finger.clientX, finger.clientY);
  const step = screen.offsetHeight / open.term.rows;
  if (!step) return;
  while (Math.abs(drag.pending) >= step) {
    const sign = drag.pending > 0 ? 1 : -1;
    drag.pending -= sign * step;
    /* A line-mode delta of one is exactly one report to a program that reports the mouse. The
       viewport scrolls by wheelDelta where the browser has it, which keeps its rate per pixel
       of travel, and Chrome derives a constructed event's from delta with the opposite sign to
       a real one's. */
    const init: LegacyWheelInit = {
      deltaY: sign,
      deltaMode: WheelEvent.DOM_DELTA_LINE,
      wheelDeltaY: -sign * step,
      clientX: point.x,
      clientY: point.y,
      bubbles: true,
      cancelable: true,
    };
    screen.dispatchEvent(new WheelEvent("wheel", init));
  }
}

/* A tap focuses the terminal, which opens the on-screen keyboard; a drag does not, and must
   not end in a click either. */
export function endTerminalTouch(event: TouchEvent): void {
  event.stopPropagation();
  const drag = TerminalStore.touch.value;
  TerminalStore.touch.value = null;
  if (!drag) return;
  if (drag.travelled >= TAP_SLOP) event.preventDefault();
  else if (event.type === "touchend") TerminalStore.terminal.value?.term.focus();
}

/* Where a point on the scaled terminal lies on the unscaled one. */
function unscaledPoint(open: OpenTerminal, clientX: number, clientY: number) {
  const { left, top } = screenOf(open).getBoundingClientRect();
  return {
    x: left + (clientX - left) / open.scale,
    y: top + (clientY - top) / open.scale,
  };
}

function unscalePointerEvent(event: MouseEvent): void {
  if (!event.isTrusted) return;
  const held =
    TerminalStore.terminalButtonHeld.value &&
    (event.type === "mousemove" || event.type === "mouseup");
  if (event.type === "mouseup") TerminalStore.terminalButtonHeld.value = false;
  const open = TerminalStore.terminal.value;
  const { target } = event;
  if (!open || open.scale >= 1 || !target) return;
  if (!held && !(target instanceof Node && open.term.element?.contains(target))) return;
  if (event.type === "mousedown") TerminalStore.terminalButtonHeld.value = true;
  event.stopImmediatePropagation();
  const point = unscaledPoint(open, event.clientX, event.clientY);
  const init: MouseEventInit = {
    bubbles: event.bubbles,
    cancelable: event.cancelable,
    composed: event.composed,
    view: event.view,
    detail: event.detail,
    screenX: event.screenX,
    screenY: event.screenY,
    clientX: point.x,
    clientY: point.y,
    ctrlKey: event.ctrlKey,
    shiftKey: event.shiftKey,
    altKey: event.altKey,
    metaKey: event.metaKey,
    button: event.button,
    buttons: event.buttons,
    relatedTarget: event.relatedTarget,
  };
  const copy =
    event instanceof WheelEvent
      ? new WheelEvent(event.type, wheelInit(event, init))
      : new MouseEvent(event.type, init);
  if (!target.dispatchEvent(copy)) event.preventDefault();
}

/* Constructed, wheelDelta would not match the original's; see moveTerminalTouch(). */
function wheelInit(event: LegacyWheelEvent, init: MouseEventInit): LegacyWheelInit {
  return {
    ...init,
    deltaX: event.deltaX,
    deltaY: event.deltaY,
    deltaZ: event.deltaZ,
    deltaMode: event.deltaMode,
    wheelDeltaX: event.wheelDeltaX,
    wheelDeltaY: event.wheelDeltaY,
  };
}

/* Replaces the mouse's events on the scaled terminal with ones at the unscaled point. It keeps the
   original from every listener registered on the window after it. */
export function followTerminalPointer(): void {
  for (const type of POINTER_EVENTS) {
    window.addEventListener(type, unscalePointerEvent, { capture: true, passive: false });
  }
}
