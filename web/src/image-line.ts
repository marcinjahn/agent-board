/* The line in which images and the message sent with them go into the prompt. */

import { controlMessageBox } from "./components/control-view.tsx";
import { inputsNow } from "./control-view.ts";
import { hostReached } from "./host-reached.ts";
import {
  holdPendingImages,
  replaceImageStatus,
  showImageStatus,
  showPendingImages,
} from "./images.ts";
import { finePointer } from "./layout.ts";
import { messageSent, resumeSend } from "./message-box.ts";
import { drawControl } from "./page.tsx";
import type { Refusal } from "./payloads.ts";
import * as ImageAttach from "./rules/image-attach.ts";
import type { Done, PendingImage } from "./rules/image-attach.ts";
import { str } from "./rules/notification-rules.ts";
import { sendForReply, sessionPath } from "./server.ts";
import * as ImageStore from "./stores/images.ts";
import type { OpenTerminal } from "./stores/terminal.ts";
import { ENTER, pressKey, sendTerminal, sendText } from "./terminal-input.ts";

/* The line of a session that takes images. */
export function openImageLine(
  open: OpenTerminal,
): ImageAttach.ImageLine<PendingImage<File>> {
  return new ImageAttach.ImageLine<PendingImage<File>>(
    {
      readiness: () => {
        if (!open.connected || !hostReached()) return "disconnected";
        if (!open.queue.isIdle() || !open.size.isSettled()) return "wait";
        return open.term.modes.bracketedPasteMode ? "ready" : "noPaste";
      },
      read: () => ImageAttach.readPrompt(open.term.buffer.active),
      upload: (entry, done) => {
        ImageStore.pending.value.sending(entry.id);
        showPendingImages();
        return uploadImage(open.sid, entry.image, done);
      },
      /* On a touch screen the focus in the message box keeps the on-screen keyboard open. */
      makeRoom: () => {
        if (!finePointer.matches) controlMessageBox()?.field.blur();
      },
      paste: (path) => {
        open.pastingPath = true;
        try {
          open.term.paste(path);
        } finally {
          open.pastingPath = false;
        }
      },
      /* Not sendInput(): neither changes the prompt. */
      hold: () => sendTerminal(open, JSON.stringify({ type: "holdPrompt" })),
      release: () =>
        sendTerminal(open, JSON.stringify({ type: "releasePrompt" })),
      sendMessage: (text) => sendText(open, text),
      pressEnter: () => pressKey(open, ENTER),
      taken: (entry) => {
        const removed = ImageStore.pending.value.remove(entry.id);
        showPendingImages();
        return removed;
      },
      kept: (entries, reason) => {
        ImageStore.pending.value.keep(entries, reason);
        showPendingImages();
      },
      resume: (entries, text) => resumeSend(open, entries, text),
      status: showImageStatus,
      replaceStatus: replaceImageStatus,
      ended: (sent) => {
        ImageStore.sending.value = false;
        drawControl({ inputs: inputsNow(open) });
        if (sent) messageSent();
      },
      idle: () => holdPendingImages(false),
    },
    {
      now: () => performance.now(),
      setTimeout: (callback, ms) => setTimeout(callback, ms),
      clearTimeout: (timer) => clearTimeout(timer),
    },
  );
}

/* The images on their way become pending ones, which showControl() then keeps for the session or
   drops. */
export function closeImageLine(open: OpenTerminal): void {
  if (!open.line) return;
  const dropped = open.line.drop();
  ImageStore.pending.value.keep(dropped.images, dropped.reason);
  open.line = null;
  ImageStore.sending.value = false;
  if (ImageStore.statusUnderWay.value) showImageStatus(null);
  showPendingImages();
  holdPendingImages(false);
}

export function pasteImages(open: OpenTerminal, images: File[]): void {
  if (!images.length) return;
  holdPendingImages(true);
  open.line?.pasteImages(
    images.map((image) => ImageStore.pending.value.enter(image)),
  );
}

/* Calls `done(refusal)` or `done(null, path)`, unless the function it returns has been called
   first, which cancels the upload. */
function uploadImage(sid: string, image: File, done: Done<string>): () => void {
  const reader = new FileReader();
  const cancelled = new AbortController();
  const answer: Done<string> = (refusal, path) => {
    if (!cancelled.signal.aborted) done(refusal, path);
  };
  reader.onerror = () => answer(ImageAttach.SENTENCES.unreadable);
  reader.onload = () => {
    const url = String(reader.result);
    const data = url.slice(url.indexOf(",") + 1);
    sendForReply(sessionPath(sid) + "/images", { data }, cancelled.signal).then(
      (reply) => {
        const body = (reply.body ?? {}) as {
          path?: unknown;
        } & Partial<Refusal>;
        const path = reply.ok && str(body.path);
        if (path) answer(null, path);
        else answer(str(body.error) || "HTTP " + reply.status);
      },
      () => answer("Could not reach the board. Try again."),
    );
  };
  reader.readAsDataURL(image);
  return () => {
    cancelled.abort();
    reader.abort();
  };
}
