/* The message box of the Control view: its height, and sending what it holds to the terminal with the
   images beside it. */

import { controlMessageBox } from "./components/control-view.tsx";
import type {
  MessageBoxElements,
  MessageSender,
} from "./components/message-box.tsx";
import { inputsNow, rescaleTerminalSoon } from "./control-view.ts";
import { hostReached } from "./host-reached.ts";
import {
  chooseImages,
  dragFilesAway,
  dragFilesOver,
  dropFiles,
  pasteIntoMessageBox,
  takeChosenImages,
} from "./image-handover.ts";
import {
  clearFinishedStatus,
  holdPendingImages,
  pendingPlacement,
  placedInThisViewport,
  placePendingImages,
  showImageStatus,
  showPendingImages,
  showPendingRow,
  withdrawTextAlone,
} from "./images.ts";
import { fitMessageField } from "./message-field.ts";
import { drawControl } from "./page.tsx";
import * as ImageAttach from "./rules/image-attach.ts";
import type { PendingImage } from "./rules/image-attach.ts";
import * as PageLayout from "./rules/page-layout.ts";
import * as ImageStore from "./stores/images.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as MessageStore from "./stores/messages.ts";
import * as TerminalStore from "./stores/terminal.ts";
import type { ImagesLeft, OpenTerminal } from "./stores/terminal.ts";
import { sendText } from "./terminal-input.ts";
import { leastRows } from "./terminal-room.ts";

/* ---------- its text ---------- */

/* The draft of the session that the Control view shows, which is what its message box holds. */
export function controlDraft(): string {
  const sid = TerminalStore.controlSid.value;
  return sid === null ? "" : MessageStore.draftOf(sid).value;
}

function emptyControlDraft(): void {
  const sid = TerminalStore.controlSid.value;
  if (sid !== null) MessageStore.draftOf(sid).value = "";
}

/* ---------- its height ---------- */

/* One line, unless LayoutStore.parts lets it grow: while it has the focus or holds text, or with
   the focus only. On a touch screen it grows only as far as the terminal keeps its fewest rows.
   While images go into the prompt it keeps its height, as the row of pending images does, unless
   the viewport changes: a changed room resizes the session, and the line then reads its screen
   anew. */
export function sizeMessageBox(): void {
  if (ImageStore.pendingHeld.value && placedInThisViewport()) {
    placePendingImages();
    return;
  }
  const elements = controlMessageBox();
  if (!elements) return;
  const { field } = elements;
  const shown = field.style.height;
  /* One line, which is where the row of pending images is placed from. */
  field.style.height = "";
  const placement = pendingPlacement();
  /* As it was on screen: showPendingRow() may measure the page before it changes anything. */
  field.style.height = shown;
  showPendingRow(placement, () =>
    fitMessageField(elements, {
      grows: LayoutStore.parts.value?.messageGrows,
      limit: LayoutStore.terminalGivesWay.value
        ? (wanted) => limitedMessageHeight(elements, wanted)
        : undefined,
    }),
  );
}

/* The room and the message box are measured in one state, and with the inputs at their lowest. */
function limitedMessageHeight(
  { box, field }: MessageBoxElements,
  wanted: number,
): number {
  const least = leastRows();
  if (!least) return wanted;
  return PageLayout.messageBoxHeight({
    wanted,
    line: field.offsetHeight,
    taken: box.getBoundingClientRect().height,
    room: least.room,
    rows: least.rows,
  });
}

export function growMessageBox(): void {
  sizeMessageBox();
  rescaleTerminalSoon();
}

/* ---------- images that were not sent ---------- */

/* What the Control view of `sid` leaves unsent as it goes off the page. */
export function imagesLeftBehind(sid: string | null): ImagesLeft | null {
  const images = ImageStore.pending.value.list();
  return sid && images.length
    ? { sid, images }
    : TerminalStore.imagesLeft.value;
}

export function putImagesBack({ images }: ImagesLeft): void {
  ImageStore.pending.value.putBack(images);
  showPendingImages();
  const failed = ImageStore.pending.value
    .list()
    .find((entry) => entry.state === "failed");
  if (failed) showImageStatus(failed.reason);
  growMessageBox();
}

/* ---------- sending ---------- */

/* The shown terminal, if the message box can be sent to it now. */
function sendableTerminal(): OpenTerminal | null {
  const open = TerminalStore.terminal.value;
  const busy = ImageStore.sending.value || ImageStore.intake.value?.isBusy();
  return open && open.connected && hostReached() && !busy ? open : null;
}

/* The images that a Send to `open` would take along. */
function imagesToSend(open: OpenTerminal | null): PendingImage<File>[] {
  return open?.line ? ImageStore.pending.value.list() : [];
}

function isEmptyMessage(text: string, images: PendingImage<File>[]): boolean {
  return text === "" && !images.length;
}

function sendMessage(): void {
  const open = sendableTerminal();
  const text = controlDraft();
  if (!open) return;
  const images = imagesToSend(open);
  if (isEmptyMessage(text, images)) return;
  clearFinishedStatus();
  if (images.length && ImageStore.pending.value.warnBeforeSend()) {
    showImageStatus(
      text === ""
        ? ImageAttach.SENTENCES.mayBeInPromptNoText
        : ImageAttach.SENTENCES.mayBeInPrompt,
    );
    return;
  }
  deliverMessage(open, images, text);
}

export function sendTextAlone(): void {
  const open = sendableTerminal();
  const text = controlDraft();
  if (!open || text === "") return;
  clearFinishedStatus();
  deliverMessage(open, [], text);
}

/* Sends at once, or through the line behind the images and whatever the line still does. */
function deliverMessage(
  open: OpenTerminal,
  images: PendingImage<File>[],
  text: string,
): void {
  if (open.line && (images.length || open.line.isBusy())) {
    beginSend(text);
    open.line.send(images, text);
    return;
  }
  sendText(open, text);
  emptyControlDraft();
}

/* The text of the Send that is under way. */
let textUnderWay = "";

function beginSend(text: string): void {
  textUnderWay = text;
  ImageStore.sending.value = true;
  holdPendingImages(true);
  drawControl({ inputs: inputsNow() });
}

/* The field is read-only during a Send, but the draft can be changed in another box. */
export function messageSent(): void {
  if (controlDraft() === textUnderWay) emptyControlDraft();
}

/* Takes up again the Send of `text` and the images of `entries`, if the page still holds just
   them. */
export function resumeSend(
  open: OpenTerminal,
  entries: PendingImage<File>[],
  text: string,
): boolean {
  const pending = ImageStore.pending.value.list();
  const unchanged =
    sendableTerminal() === open &&
    controlDraft() === text &&
    pending.length === entries.length &&
    pending.every((entry, at) => entry.id === entries[at]?.id);
  if (!unchanged) return false;
  clearFinishedStatus();
  beginSend(text);
  return true;
}

/* ---------- what the box does ---------- */

function markDrop(messageDrop: boolean): void {
  drawControl({ messageDrop });
}

/* Types the message into the terminal as the user's own keys would be. */
export const terminalSender: MessageSender = {
  send: sendMessage,
  nothingToSend: (text) =>
    isEmptyMessage(text, imagesToSend(TerminalStore.terminal.value)),
  typed: () => {
    if (controlDraft() === "") withdrawTextAlone();
  },
  pictures: {
    paste: (event) => pasteIntoMessageBox(event),
    dragOver: (event) => dragFilesOver(event, markDrop),
    dragAway: (event) => dragFilesAway(event, markDrop),
    drop: (event) => dropFiles(event, "message-box", markDrop),
    choose: (field) => chooseImages(field),
    chosen: (field) => takeChosenImages(field),
  },
};
