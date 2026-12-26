/* The handle between two columns, with which the user sets the width of the one before it. */

import type { TargetedEvent, TargetedKeyboardEvent, TargetedPointerEvent } from "preact";
import { useState } from "preact/hooks";

import { markDragging } from "../frame.ts";
import { HANDLES, adjustmentOf, readStoredWidth, resizeColumns } from "../layout.ts";
import { pageScript } from "../page-script.ts";
import type { DividerValues } from "../rules/page-layout.ts";
import * as LayoutStore from "../stores/layout.ts";
import type { Adjustment, ColumnHandle, HandleDrag, HandleId } from "../stores/layout.ts";
import * as Remembered from "../stores/remembered.ts";

const KEYS_END_MS = 250;

export type HandleProps = {
  id: HandleId;
  class: string;
  label: string;
  /** The id of the part it sizes. */
  controls: string;
  /** Undefined until the handle was first on screen. */
  values: DividerValues | undefined;
};

export function Handle({ id, class: name, label, controls, values }: HandleProps) {
  const [dragging, setDragging] = useState(false);
  const handle = HANDLES[id];
  const endDrag = (event: PointerEvent) => {
    if (dragOf(handle, event)) endAdjustment();
  };
  return (
    <div
      id={id}
      class={dragging ? `${name} dragging` : name}
      role="separator"
      tabindex={0}
      aria-orientation="vertical"
      aria-label={label}
      aria-controls={controls}
      aria-valuenow={values?.now}
      aria-valuemin={values?.min}
      aria-valuemax={values?.max}
      aria-valuetext={values?.text}
      onPointerDown={(event) => startDrag(handle, event, setDragging)}
      onPointerMove={(event) => moveHandle(handle, event)}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onLostPointerCapture={endDrag}
      onDblClick={() => resetHandle(handle)}
      onKeyDown={(event) => pressKey(handle, event)}
      onKeyUp={(event) => releaseKey(handle, event)}
      onBlur={() => endKeys(handle)}
      onMouseDown={keepFocus}
    />
  );
}

/* Keeps the focus where it is and selects no text. Cancelling pointerdown would not do: the
   browser would then send no mousedown at all. */
function keepFocus(event: TargetedEvent): void {
  event.preventDefault();
}

/* ---------- an adjustment ---------- */

/* An adjustment is one change of a handle's width by the user, from its first step to its end.
   The width is stored and the session resized only at the end. There is none for a handle that
   is not on screen. */
function startAdjustment(handle: ColumnHandle): Adjustment | null {
  endAdjustment();
  const width = handle.shownWidth();
  if (width === null) return null;
  const adjustment: Adjustment = {
    handle,
    from: width,
    width,
    text: null,
    reset: false,
    storedMeanwhile: false,
    counted: false,
    drag: null,
    keysDown: [],
    endTimer: 0,
  };
  LayoutStore.adjustment.value = adjustment;
  pageScript().terminalAdjustment.started();
  return adjustment;
}

/* A step of an adjustment, unlike the press that starts a drag, is a use of the page. Only the
   first one counts: a later one would undo a loss of the focus in the middle of the adjustment.
   The adjustment has started by then, so the size asked for by this use waits for its end. */
function countAsUse(adjustment: Adjustment): void {
  if (adjustment.counted) return;
  adjustment.counted = true;
  pageScript().terminalAdjustment.used();
}

function adjustWidth(adjustment: Adjustment, wanted: number): void {
  countAsUse(adjustment);
  const width = adjustment.handle.clamp(wanted);
  if (width === null) return;
  adjustment.width = width;
  adjustment.text = adjustment.handle.text(width);
  adjustment.reset = false;
  resizeColumns();
}

function resetWidth(adjustment: Adjustment): void {
  countAsUse(adjustment);
  const width = adjustment.handle.storedWidth(null);
  if (width === null) return;
  adjustment.width = width;
  adjustment.text = null;
  adjustment.reset = true;
  resizeColumns();
}

function endAdjustment(cut = false): void {
  const ended = LayoutStore.adjustment.value;
  if (!ended) return;
  LayoutStore.adjustment.value = null;
  clearTimeout(ended.endTimer);
  if (ended.drag) ended.drag.release();
  const widthChanged = ended.width !== ended.from;
  if (widthChanged || ended.reset) {
    ended.handle.stored.value = ended.handle.read(ended.text);
    Remembered.storeValue(ended.handle.key, ended.text);
  } else if (ended.storedMeanwhile) {
    readStoredWidth(ended.handle);
  }
  resizeColumns();
  if (cut) pageScript().terminalAdjustment.cut();
  else pageScript().terminalAdjustment.ended(widthChanged);
}

/* Ends the adjustment going on because the terminal goes. */
export function cutAdjustment(): void {
  endAdjustment(true);
}

/* Ends the adjustment going on if its handle went. */
export function cutStrandedAdjustment(): void {
  const adjustment = LayoutStore.adjustment.value;
  if (adjustment && !adjustment.handle.stands()) cutAdjustment();
}

/* ---------- by the pointer ---------- */

function startDrag(
  handle: ColumnHandle,
  event: TargetedPointerEvent<HTMLElement>,
  setDragging: (on: boolean) => void,
): void {
  if (!event.isPrimary || event.button !== 0) return;
  const adjustment = startAdjustment(handle);
  if (!adjustment) return;
  const element = event.currentTarget;
  const pointer = event.pointerId;
  adjustment.drag = {
    pointer,
    startX: event.clientX,
    lastX: event.clientX,
    startWidth: adjustment.width,
    release() {
      setDragging(false);
      markDragging(false);
      if (element.hasPointerCapture(pointer)) element.releasePointerCapture(pointer);
    },
  };
  element.setPointerCapture(pointer);
  setDragging(true);
  markDragging(true);
}

/* The drag that `event` belongs to. */
function dragOf(handle: ColumnHandle, event: PointerEvent): HandleDrag | null {
  const drag = adjustmentOf(handle)?.drag;
  return drag && drag.pointer === event.pointerId ? drag : null;
}

function moveHandle(handle: ColumnHandle, event: PointerEvent): void {
  const adjustment = adjustmentOf(handle);
  const drag = dragOf(handle, event);
  if (!adjustment || !drag || event.clientX === drag.lastX) return;
  drag.lastX = event.clientX;
  adjustWidth(adjustment, drag.startWidth + event.clientX - drag.startX);
}

function resetHandle(handle: ColumnHandle): void {
  const adjustment = startAdjustment(handle);
  if (!adjustment) return;
  resetWidth(adjustment);
  endAdjustment();
}

/* ---------- by the keyboard ---------- */

/* A run of key presses on a handle, held keys included, is one adjustment. A key of the handle
   is stopped, so that the arrows do not also step between sessions. */
function pressKey(handle: ColumnHandle, event: TargetedKeyboardEvent<HTMLElement>): void {
  const width = handle.shownWidth();
  const action = width === null ? null : handle.keyAction(event, width);
  if (!action) return;
  event.preventDefault();
  event.stopPropagation();
  if (LayoutStore.adjustment.value?.drag) return;
  const adjustment = adjustmentOf(handle) ?? startAdjustment(handle);
  if (!adjustment) return;
  clearTimeout(adjustment.endTimer);
  if (!adjustment.keysDown.includes(event.code)) adjustment.keysDown.push(event.code);
  if ("reset" in action) resetWidth(adjustment);
  else adjustWidth(adjustment, action.width);
}

/* The key is known by its code: a modifier pressed meanwhile does not keep it held. */
function releaseKey(handle: ColumnHandle, event: KeyboardEvent): void {
  const adjustment = adjustmentOf(handle);
  if (!adjustment) return;
  const held = adjustment.keysDown.indexOf(event.code);
  if (held < 0) return;
  adjustment.keysDown.splice(held, 1);
  if (!adjustment.keysDown.length)
    adjustment.endTimer = window.setTimeout(endAdjustment, KEYS_END_MS);
}

/* A drag does not depend on the focus. */
function endKeys(handle: ColumnHandle): void {
  const adjustment = adjustmentOf(handle);
  if (adjustment && !adjustment.drag) endAdjustment();
}
