/* Pause all: its question, its request and its report. */

import { CONFIRM_MS } from "./end-session.ts";
import { hostReached } from "./host-reached.ts";
import { redraw, requestRedraw } from "./redraw.ts";
import { pauseAll, sessionsAtWork } from "./session-pausing.ts";
import * as ControlsStore from "./stores/session-controls.ts";

export type PauseAllSnapshot = {
  /** How many sessions it would ask. */
  atWork: number;
  /** Its request is on its way. */
  pausing: boolean;
  asking: boolean;
  /** A sentence each. */
  report: string[] | null;
};

/* Null where the server has no session controls. */
export function readPauseAll(): PauseAllSnapshot | null {
  if (ControlsStore.controls.value === null) return null;
  const atWork = sessionsAtWork().length;
  const pausing = ControlsStore.pausingAll.value;
  return {
    atWork,
    pausing,
    asking: ControlsStore.pauseAllConfirm.value && atWork > 0 && !pausing,
    report: ControlsStore.pauseAllReport.value,
  };
}

/* The question goes away by itself, so that a press meant for another moment pauses nothing. */
function confirmPauseAll(asking: boolean): void {
  clearTimeout(ControlsStore.pauseAllConfirmTimer.value);
  ControlsStore.pauseAllConfirm.value = asking;
  if (!asking) return;
  ControlsStore.pauseAllConfirmTimer.value = window.setTimeout(() => {
    ControlsStore.pauseAllConfirm.value = false;
    requestRedraw();
  }, CONFIRM_MS);
}

export function askToPauseAll(): void {
  if (!hostReached()) return;
  confirmPauseAll(true);
  redraw();
}

export function takeBackPauseAll(): void {
  confirmPauseAll(false);
  redraw();
}

export async function confirmedPauseAll(force: boolean): Promise<void> {
  if (!hostReached()) return;
  confirmPauseAll(false);
  await pauseAll(force);
}

export function dismissPauseAllReport(): void {
  ControlsStore.pauseAllReport.value = null;
  redraw();
}
