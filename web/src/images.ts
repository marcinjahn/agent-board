/* The images on their way into the prompt: their status line, their row and where it stands. */

import { pendingRow } from "./components/pending-images.tsx";
import { statusElements } from "./components/image-status.tsx";
import { controlBox } from "./components/control-view.tsx";
import { terminalFrame } from "./components/terminal-frame.tsx";
import { inputsNow, rescaleTerminalSoon } from "./control-view.ts";
import { cssValue } from "./css-values.ts";
import { growMessageBox } from "./message-box.ts";
import { visibleHeight } from "./on-screen-keyboard.ts";
import {
  barBottom,
  barHeight,
  drawControl,
  drawnControl,
  placesBarHeight,
} from "./page.tsx";
import { keepPlace } from "./place.ts";
import * as ImageAttach from "./rules/image-attach.ts";
import * as PageLayout from "./rules/page-layout.ts";
import type { PendingPlacement } from "./rules/page-layout.ts";
import * as ImageStore from "./stores/images.ts";
import * as LayoutStore from "./stores/layout.ts";

/* ---------- the status line ---------- */

/* A refusal must outlast the sentences about images under way, also those that start after it. */
export function refuseImages(sentences: string[]): void {
  ImageStore.imageRefusals.value = [
    ...new Set([...ImageStore.imageRefusals.value, ...sentences]),
  ];
  if (!ImageStore.statusUnderWay.value) showImageStatus(null);
}

/* Null clears the status line. A sentence about work still under way cannot be closed. */
export function showImageStatus(given: string | null, underWay = false): void {
  const offersTextAlone = given === ImageAttach.SENTENCES.mayBeInPrompt;
  const sentence = underWay
    ? (given ?? "")
    : [...(given ? [given] : []), ...ImageStore.imageRefusals.value].join(
        " · ",
      );
  const appears = !drawnControl().status.sentence !== !sentence;
  ImageStore.statusGiven.value = given;
  ImageStore.statusUnderWay.value = !!sentence && underWay;
  drawControl({
    status: {
      sentence,
      underWay: ImageStore.statusUnderWay.value,
      offersTextAlone,
    },
  });
  statusElements().text.scrollTop = 0;
  fitImageStatus();
  /* In the flow, a line that comes or goes changes the terminal's room. */
  if (appears && LayoutStore.shortUpright.value) rescaleTerminalSoon();
}

/* Shows `sentence` in place of `said`, unless the status line was given something else since. */
export function replaceImageStatus(said: string, sentence: string): void {
  if (ImageStore.statusGiven.value === said) showImageStatus(sentence);
}

/* Keeps the status line within what is seen above its lower edge. A text that does not fit
   scrolls, and only then does the line take the pointer and the focus from the terminal under
   it. */
export function fitImageStatus(): void {
  const { line, text } = statusElements();
  const shown = !!drawnControl().status.sentence;
  const room = shown
    ? PageLayout.statusRoom({
        viewTop: controlBox().view.getBoundingClientRect().top,
        covered: barBottom(),
        bottom: line.getBoundingClientRect().bottom,
      }) + "px"
    : "";
  if (line.style.maxHeight !== room) line.style.maxHeight = room;
  drawControl({
    statusScrolls: shown && text.scrollHeight > text.clientHeight,
  });
}

export function clearFinishedStatus(): void {
  if (ImageStore.statusUnderWay.value) return;
  ImageStore.imageRefusals.value = [];
  showImageStatus(null);
}

/* The warning with "Send the text alone" gives way to the one for an empty message box. */
export function withdrawTextAlone(): void {
  if (drawnControl().status.offersTextAlone)
    showImageStatus(ImageAttach.SENTENCES.mayBeInPromptNoText);
}

/* ---------- the row of pending images ---------- */

export function showPendingImages(): void {
  const had = drawnControl().pending.length > 0;
  /* Copies, because the entries are changed in place. */
  const pending = ImageStore.pending.value
    .list()
    .map((entry) => ({ ...entry }));
  drawControl({ pending, inputs: inputsNow() });
  if (had !== pending.length > 0) rescaleTerminalSoon();
}

export function removePendingImage(id: number): void {
  ImageStore.pending.value.remove(id);
  showPendingImages();
}

export function dropPendingImages(): void {
  ImageStore.pickerStale.value = true;
  ImageStore.intake.value?.drop();
  ImageStore.imageRefusals.value = [];
  ImageStore.pendingHeld.value = false;
  ImageStore.pendingPlacement.value = null;
  ImageStore.pending.value.clear();
  showImageStatus(null);
  showPendingImages();
  /* At once, so that a terminal opened next is measured without the row. */
  placePendingImages();
}

/* While held, the room the row and the message box take stays as it is, even once they are
   empty. */
export function holdPendingImages(held: boolean): void {
  ImageStore.pendingHeld.value = held;
  if (!held) growMessageBox();
}

/* The height the terminal and the inputs share: the Control pane's own, or all that is seen of the
   page. */
function heightAround(): number {
  return LayoutStore.arrangement.value === "desk"
    ? controlBox().view.offsetHeight
    : visibleHeight();
}

/* Whether the row was last placed in the viewport as it is now. */
export function placedInThisViewport(): boolean {
  const placed = ImageStore.pendingPlacement.value;
  return (
    !!placed &&
    placed.width === window.innerWidth &&
    placed.height === heightAround()
  );
}

export function placePendingImages(): void {
  showPendingRow(pendingPlacement());
}

/* Shows the row where `placement` says and then runs `sizeInputs`, if given. A row that comes,
   goes or moves can change the page's height. One that stays does not, so the lists are not
   measured at every key typed. */
export function showPendingRow(
  placement: PendingPlacement,
  sizeInputs?: () => void,
): void {
  const hidden = placement.place === "none";
  const over = placement.place === "over";
  ImageStore.pendingPlacement.value = placement;
  const before = drawnControl().pendingRow;
  const show = () => {
    drawControl({ pendingRow: { hidden, over } });
    sizeInputs?.();
  };
  if (before.hidden === hidden && before.over === over) show();
  else keepPlace(show);
  fitImageStatus();
}

/* Where PageLayout.pendingRow() puts the row. Where the terminal gives way to the inputs the
   message box must be one line high here. */
export function pendingPlacement(): PendingPlacement {
  const { view, input } = controlBox();
  const frame = terminalFrame();
  const style = getComputedStyle(frame);
  const gap = parseFloat(getComputedStyle(input).rowGap) || 0;
  const { hidden, over } = drawnControl().pendingRow;
  const inFlow = !hidden && !over;
  return PageLayout.pendingRow(ImageStore.pendingPlacement.value, {
    images: ImageStore.pending.value.list().length,
    held: ImageStore.pendingHeld.value,
    compact: LayoutStore.terminalGivesWay.value,
    width: window.innerWidth,
    height: heightAround(),
    above:
      frame.getBoundingClientRect().top -
      view.getBoundingClientRect().top +
      barHeight() +
      placesBarHeight() +
      (frame.offsetHeight - frame.clientHeight) +
      parseFloat(style.paddingTop) +
      parseFloat(style.paddingBottom),
    inputs:
      input.getBoundingClientRect().height -
      (inFlow ? pendingRow().offsetHeight + gap : 0),
    row: parseFloat(cssValue("--pending-height")) + gap,
  });
}
