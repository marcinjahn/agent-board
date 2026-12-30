/* The message to a session: its field, Send, and the button for pictures. Where the box stands gives
   it what sends the message and how the field grows, so that several can stand on the page. */

import type { RefObject } from "preact";
import {
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
} from "preact/hooks";
import { effect, untracked } from "@preact/signals";

import * as MessageStore from "../stores/messages.ts";
import { hostHeld } from "./host-held.ts";
import { keepFocus } from "./keep-focus.ts";
import { Icon } from "./marks.tsx";

/* What is done with pictures given to the box. */
export type PictureIntake = {
  paste: (event: ClipboardEvent) => void;
  dragOver: (event: DragEvent) => void;
  dragAway: (event: DragEvent) => void;
  drop: (event: DragEvent) => void;
  /** Opens the browser's file chooser, which is `field`. */
  choose: (field: HTMLInputElement) => void;
  chosen: (field: HTMLInputElement) => void;
};

export type MessageSender = {
  send: () => void;
  /** Whether send() would find nothing to send, with `text` in the field. */
  nothingToSend: (text: string) => boolean;
  /** The user changed the text of this box. */
  typed: () => void;
  /** For a sender of text alone, what a press of the picture button does. */
  pictures: PictureIntake | { openElsewhere: () => void };
};

export type MessageBoxElements = {
  box: HTMLElement;
  field: HTMLTextAreaElement;
};

/* The id of Control's box, which another part of the page names as what it leads to. */
export const CONTROL_BOX_ID = "control-message";

export type MessageBoxProps = {
  place: "control" | "overview";
  /** The session whose draft the box shows, or null for none. */
  sid: string | null;
  sender: MessageSender;
  /** Gives the field its height, after its text or its focus changed. */
  grow: (elements: MessageBoxElements) => void;
  /** Holds the elements of the box while it is on the page. */
  elements?: RefObject<MessageBoxElements | null>;
  shown?: boolean;
  /** It stands on the page, and nothing of it can be reached. */
  inert?: boolean;
  /** What the empty field says, for a box with little room. */
  placeholder?: string;
  /** Files are dragged over it. */
  dropTarget?: boolean;
  takesImages: boolean;
  /** The types of images the file chooser offers. */
  accept?: string;
  /** The session is ending. */
  ending?: boolean;
  /** What is sent is taken. */
  sends: boolean;
  /** A message with images is on its way. */
  sending?: boolean;
  /** Images are being made ready. */
  preparing?: boolean;
};

/* A component of its own, so that typing draws nothing else of the box. Not all that `quiet` reads
   is a signal, so the box gives a new one each time it draws. The box itself reads no signal: with
   one it would draw only when its props change, which a removed image does not do. A quiet Send stays
   focusable, or the keyboard's focus would be lost as the field empties. */
function SendButton({
  disabled,
  quiet,
  send,
}: {
  disabled: boolean;
  quiet: () => boolean;
  send: () => void;
}) {
  return (
    <button
      type="button"
      class="btn primary message-send"
      title="Send (Ctrl+Enter)"
      disabled={disabled}
      aria-disabled={quiet() ? "true" : undefined}
      onPointerDown={keepFocus}
      onClick={send}
      {...hostHeld()}
    >
      Send
    </button>
  );
}

/* Held while the host is away only where it adds to its own box. */
export function PictureButton({
  addsHere,
  disabled,
  hidden,
  add,
}: {
  addsHere: boolean;
  disabled: boolean;
  hidden: boolean;
  add: () => void;
}) {
  return (
    <button
      type="button"
      class="btn image-add"
      aria-label="Add images"
      title="Add images"
      disabled={disabled}
      hidden={hidden}
      onPointerDown={keepFocus}
      onClick={add}
      {...(addsHere ? hostHeld() : {})}
    >
      <Icon name="image" />
    </button>
  );
}

export function MessageBox(props: MessageBoxProps) {
  const { sid, sender, sends, sending = false } = props;
  const box = useRef<HTMLDivElement>(null);
  const text = useRef<HTMLTextAreaElement>(null);
  const files = useRef<HTMLInputElement>(null);
  const intake = "paste" in sender.pictures ? sender.pictures : null;

  const present = (): MessageBoxElements | null =>
    box.current && text.current
      ? { box: box.current, field: text.current }
      : null;
  useImperativeHandle<MessageBoxElements | null, MessageBoxElements | null>(
    props.elements,
    present,
    [],
  );

  const grow = () => {
    const elements = present();
    if (elements) props.grow(elements);
  };
  const latestGrow = useRef(grow);
  latestGrow.current = grow;

  /* The draft writes the field, and no render does: the terminal takes its size from the height the
     field has right after a change, and a field that holds the text already keeps its caret. */
  const draft = useMemo(
    () => (sid === null ? null : MessageStore.draftOf(sid)),
    [sid],
  );
  useLayoutEffect(
    () =>
      effect(() => {
        const written = draft?.value ?? "";
        const field = text.current;
        if (!field || field.value === written) return;
        field.value = written;
        untracked(() => latestGrow.current());
      }),
    [draft],
  );

  const type = (field: HTMLTextAreaElement) => {
    if (draft) draft.value = field.value;
    sender.typed();
    grow();
  };
  const sendOnChord = (event: KeyboardEvent) => {
    if (
      event.key !== "Enter" ||
      !(event.ctrlKey || event.metaKey) ||
      event.isComposing
    )
      return;
    event.preventDefault();
    sender.send();
  };
  const addPictures = () => {
    if ("openElsewhere" in sender.pictures) sender.pictures.openElsewhere();
    else if (files.current) sender.pictures.choose(files.current);
  };

  return (
    <div
      class={props.dropTarget ? "message-box drop-target" : "message-box"}
      id={props.place === "control" ? CONTROL_BOX_ID : undefined}
      data-place={props.place}
      hidden={props.shown === false}
      inert={props.inert}
      ref={box}
      onPaste={intake?.paste}
      onDragOver={intake?.dragOver}
      onDragLeave={intake?.dragAway}
      onDrop={intake?.drop}
    >
      <PictureButton
        addsHere={!!intake}
        disabled={!!intake && (!sends || sending)}
        hidden={!props.takesImages}
        add={addPictures}
      />
      <textarea
        class="field message-text"
        rows={1}
        placeholder={props.placeholder ?? "Message to the session"}
        aria-label="Message to the session"
        disabled={props.ending}
        readOnly={sending}
        ref={text}
        onInput={(event) => type(event.currentTarget)}
        onFocus={grow}
        onBlur={grow}
        onKeyDown={sendOnChord}
      />
      <SendButton
        disabled={!sends || sending || !!props.preparing}
        quiet={() => sender.nothingToSend(draft?.value ?? "")}
        send={sender.send}
      />
      {intake && (
        <input
          type="file"
          multiple
          hidden
          accept={props.accept}
          ref={files}
          onChange={(event) => intake.chosen(event.currentTarget)}
        />
      )}
    </div>
  );
}
