/* The message to the session, with the button that adds images to it. */

import { createRef } from "preact";

import {
  chooseImages,
  dragFilesAway,
  dragFilesOver,
  dropFiles,
  pasteIntoMessageBox,
  takeChosenImages,
} from "../image-handover.ts";
import { growMessageBox, messageTyped, sendMessage } from "../message-box.ts";
import { drawControl } from "../page.tsx";
import { keepFocus } from "./keep-focus.ts";
import { Icon } from "./marks.tsx";

const box = createRef<HTMLDivElement>();
const text = createRef<HTMLTextAreaElement>();
const files = createRef<HTMLInputElement>();

/* Its text and height are the message box's own (`message-box.ts`); no render writes them. */
export function messageField(): HTMLTextAreaElement {
  if (!text.current) throw new Error("the message box is not on the page");
  return text.current;
}

export function messageBoxHeight(): number {
  return box.current?.getBoundingClientRect().height ?? 0;
}

function markDrop(messageDrop: boolean): void {
  drawControl({ messageDrop });
}

function sendOnChord(event: KeyboardEvent): void {
  if (event.key !== "Enter" || !(event.ctrlKey || event.metaKey) || event.isComposing) return;
  event.preventDefault();
  sendMessage();
}

export type MessageBoxProps = {
  shown: boolean;
  /** Files are dragged over it. */
  dropTarget: boolean;
  takesImages: boolean;
  /** The session is ending. */
  ending: boolean;
  /** The terminal takes what is sent. */
  sends: boolean;
  /** A message with images is on its way. */
  sending: boolean;
  /** Images are being made ready. */
  preparing: boolean;
};

export function MessageBox(props: MessageBoxProps) {
  return (
    <div
      class={props.dropTarget ? "message-box drop-target" : "message-box"}
      id="message-box"
      hidden={!props.shown}
      ref={box}
      onPaste={pasteIntoMessageBox}
      onDragOver={(event) => dragFilesOver(event, markDrop)}
      onDragLeave={(event) => dragFilesAway(event, markDrop)}
      onDrop={(event) => dropFiles(event, "message-box", markDrop)}
    >
      <button
        type="button"
        class="btn"
        id="image-add"
        aria-label="Add images"
        title="Add images"
        disabled={!props.sends || props.sending}
        hidden={!props.takesImages}
        onPointerDown={keepFocus}
        onClick={() => {
          if (files.current) chooseImages(files.current);
        }}
      >
        <Icon name="image" />
      </button>
      <textarea
        id="message-text"
        class="field"
        rows={1}
        placeholder="Message to the session"
        aria-label="Message to the session"
        disabled={props.ending}
        readOnly={props.sending}
        ref={text}
        onInput={messageTyped}
        onFocus={growMessageBox}
        onBlur={growMessageBox}
        onKeyDown={sendOnChord}
      />
      <button
        type="button"
        class="btn primary"
        id="message-send"
        title="Send (Ctrl+Enter)"
        disabled={!props.sends || props.sending || props.preparing}
        onPointerDown={keepFocus}
        onClick={sendMessage}
      >
        Send
      </button>
    </div>
  );
}

/* What opens the browser's file chooser. */
export function ImageField({ accept }: { accept: string }) {
  return (
    <input
      type="file"
      id="image-field"
      multiple
      hidden
      accept={accept}
      ref={files}
      onChange={(event) => takeChosenImages(event.currentTarget)}
    />
  );
}
