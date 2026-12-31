/* Pause all: the choice of what it pauses, its question, its request and its report. */

import { CONFIRM_MS } from "./end-session.ts";
import { hostReached } from "./host-reached.ts";
import { redraw, requestRedraw } from "./redraw.ts";
import { PAUSE_TARGETS } from "./rules/pause-target.ts";
import type { PauseTarget } from "./rules/pause-target.ts";
import { pauseAll, sessionsAtWork } from "./session-pausing.ts";
import * as BoardStore from "./stores/board.ts";
import { PAUSE_TARGET_KEY, storeValue } from "./stores/remembered.ts";
import * as ControlsStore from "./stores/session-controls.ts";

/* One entry of the list to choose what to pause. */
export type PauseTargetEntry = {
  target: PauseTarget;
  /** How many sessions it would ask. Null as `atWork` of the snapshot is. */
  atWork: number | null;
};

export type PauseAllSnapshot = {
  target: PauseTarget;
  /** How many sessions it would ask. Null until the server has said what can be done with them. */
  atWork: number | null;
  /** Its request is on its way. */
  pausing: boolean;
  asking: boolean;
  /** A sentence each. */
  report: string[] | null;
  /** The list to choose the target from, or null while it is closed. */
  targets: PauseTargetEntry[] | null;
};

/* Null where the server has no session controls, and before there is a board to draw. */
export function readPauseAll(): PauseAllSnapshot | null {
  if (BoardStore.phase.value === "loading") return null;
  if (ControlsStore.controlsAbsent.value) return null;
  const said = ControlsStore.controls.value !== null;
  const count = (of: PauseTarget) => (said ? sessionsAtWork(of).length : null);
  const target = ControlsStore.pauseTarget.value;
  const atWork = count(target);
  const pausing = ControlsStore.pausingAll.value;
  return {
    target,
    atWork,
    pausing,
    asking: ControlsStore.pauseAllConfirm.value && !!atWork && !pausing,
    report: ControlsStore.pauseAllReport.value,
    targets: ControlsStore.pauseTargetsOpen.value
      ? PAUSE_TARGETS.map((of) => ({ target: of, atWork: count(of) }))
      : null,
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

/* The list and the question are never open together. */
export function openPauseTargets(): void {
  confirmPauseAll(false);
  ControlsStore.pauseTargetsOpen.value = true;
  redraw();
}

export function closePauseTargets(): void {
  if (!ControlsStore.pauseTargetsOpen.value) return;
  ControlsStore.pauseTargetsOpen.value = false;
  redraw();
}

export function choosePauseTarget(target: PauseTarget): void {
  ControlsStore.pauseTarget.value = target;
  storeValue(PAUSE_TARGET_KEY, target);
  closePauseTargets();
}

export function askToPauseAll(): void {
  if (!hostReached()) return;
  ControlsStore.pauseTargetsOpen.value = false;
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
  await pauseAll(force, ControlsStore.pauseTarget.value);
}

export function dismissPauseAllReport(): void {
  ControlsStore.pauseAllReport.value = null;
  redraw();
}
