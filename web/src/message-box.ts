/* The message box: its height, and sending what it holds with the images beside it. */

import { messageBoxHeight, messageField } from "./components/message-box.tsx";
import { inputsNow, rescaleTerminalSoon } from "./control-view.ts";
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
import { drawControl } from "./page.tsx";
import * as ImageAttach from "./rules/image-attach.ts";
import type { PendingImage } from "./rules/image-attach.ts";
import * as PageLayout from "./rules/page-layout.ts";
import * as ImageStore from "./stores/images.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as TerminalStore from "./stores/terminal.ts";
import type { MessageLeft, OpenTerminal } from "./stores/terminal.ts";
import { sendText } from "./terminal-input.ts";
import { leastRows } from "./terminal-room.ts";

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
  const field = messageField();
  const shown = field.style.height;
  /* One line, which is where the row of pending images is placed from. */
  field.style.height = "";
  const placement = pendingPlacement();
  /* As it was on screen: showPendingRow() may measure the page before it changes anything. */
  field.style.height = shown;
  showPendingRow(placement, fitMessageText);
}

function fitMessageText(): void {
  const field = messageField();
  const grows = LayoutStore.parts.value?.messageGrows;
  const limited = LayoutStore.terminalGivesWay.value;
  const focused = document.activeElement === field;
  field.style.height = "";
  if (!focused && !(grows === "focus-or-text" && field.value !== "")) return;
  field.style.height = "auto";
  const borders = field.offsetHeight - field.clientHeight;
  const wanted = field.scrollHeight + borders;
  field.style.height = (limited ? limitedMessageHeight(wanted) : wanted) + "px";
  if (limited && focused) revealCaret(field);
}

/* A browser scrolls a field to its caret at a key typed, but not when the field gets lower or
   narrower. A copy holding the text as far as the end of the caret's word ends with the caret's
   line. */
function revealCaret(field: HTMLTextAreaElement): void {
  if (field.scrollHeight <= field.clientHeight) return;
  const caret = field.selectionEnd;
  const copy = document.createElement("textarea");
  copy.className = "field";
  copy.rows = 1;
  copy.setAttribute("aria-hidden", "true");
  Object.assign(copy.style, {
    position: "absolute",
    visibility: "hidden",
    overflow: "hidden",
    width: field.clientWidth + 2 * field.clientLeft + "px",
    height: "0",
    minHeight: "0",
  });
  const restOfWord = /^\S*/.exec(field.value.slice(caret))?.[0] ?? "";
  copy.value = field.value.slice(0, caret) + restOfWord;
  field.after(copy);
  const style = getComputedStyle(copy);
  const bottom = copy.scrollHeight;
  const top =
    bottom - parseFloat(style.paddingBottom) - parseFloat(style.lineHeight);
  copy.remove();
  field.scrollTop = Math.max(
    Math.min(field.scrollTop, top),
    bottom - field.clientHeight,
  );
}

/* Called while the field's height is auto, which is one line: the room and the message box are
   then measured in one state, and with the inputs at their lowest. */
function limitedMessageHeight(wanted: number): number {
  const least = leastRows();
  if (!least) return wanted;
  return PageLayout.messageBoxHeight({
    wanted,
    line: messageField().offsetHeight,
    taken: messageBoxHeight(),
    room: least.room,
    rows: least.rows,
  });
}

export function growMessageBox(): void {
  sizeMessageBox();
  rescaleTerminalSoon();
}

export function messageTyped(): void {
  if (messageField().value === "") withdrawTextAlone();
  growMessageBox();
}

export function emptyMessageBox(): void {
  const field = messageField();
  field.value = "";
  field.style.height = "";
}

/* ---------- what was not sent ---------- */

/* What the Control view of `sid` leaves unsent as it goes off the page. */
export function messageLeftBehind(sid: string | null): MessageLeft | null {
  const text = messageField().value;
  const images = ImageStore.pending.value.list();
  return sid && (text || images.length)
    ? { sid, text, images }
    : TerminalStore.messageLeft.value;
}

export function putMessageBack(message: MessageLeft): void {
  messageField().value = message.text;
  ImageStore.pending.value.putBack(message.images);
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
  return open && open.connected && !busy ? open : null;
}

export function sendMessage(): void {
  const open = sendableTerminal();
  const text = messageField().value;
  if (!open) return;
  const images = open.line ? ImageStore.pending.value.list() : [];
  if (text === "" && !images.length) return;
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
  const text = messageField().value;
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
    beginSend();
    open.line.send(images, text);
    return;
  }
  sendText(open, text);
  messageField().value = "";
  growMessageBox();
}

function beginSend(): void {
  ImageStore.sending.value = true;
  holdPendingImages(true);
  drawControl({ inputs: inputsNow() });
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
    messageField().value === text &&
    pending.length === entries.length &&
    pending.every((entry, at) => entry.id === entries[at]?.id);
  if (!unchanged) return false;
  clearFinishedStatus();
  beginSend();
  return true;
}
