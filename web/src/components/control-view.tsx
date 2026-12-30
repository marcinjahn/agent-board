/* The Control view: the session's terminal with its bar, the message box and the key row. */

import { createRef } from "preact";

import { growMessageBox, terminalSender } from "../message-box.ts";
import type { PendingImage } from "../rules/image-attach.ts";
import * as TerminalStore from "../stores/terminal.ts";
import { ControlBar } from "./control-bar.tsx";
import type { ControlBarProps } from "./control-bar.tsx";
import { ImageStatus } from "./image-status.tsx";
import type { StatusSnapshot } from "./image-status.tsx";
import { KeyRow } from "./key-row.tsx";
import { MessageBox } from "./message-box.tsx";
import type { MessageBoxElements } from "./message-box.tsx";
import { EndNote } from "./note.tsx";
import { PendingImages } from "./pending-images.tsx";
import type { PendingRowPlace } from "./pending-images.tsx";
import { TerminalFrame } from "./terminal-frame.tsx";

export type ControlSnapshot = ControlBarProps & {
  shown: boolean;
  /** What stands in place of the terminal, or "". */
  hint: string;
  /** The bar and all below it. */
  live: boolean;
  /** The session is ending, so nothing more is sent to it. */
  ending: boolean;
  messageBox: boolean;
  /** The session whose draft the message box shows, or null while it takes none. */
  messageSid: string | null;
  keyRow: boolean;
  messageDrop: boolean;
  inputs: {
    /** The terminal takes what is sent. */
    connected: boolean;
    /** A message with images is on its way. */
    sending: boolean;
    /** Images are being made ready. */
    preparing: boolean;
  };
  takesImages: boolean;
  /** The types of images the file chooser offers. */
  accept: string;
  status: StatusSnapshot;
  /** The status is longer than its room. */
  statusScrolls: boolean;
  pending: PendingImage<File>[];
  pendingRow: PendingRowPlace;
};

const view = createRef<HTMLElement>();
const live = createRef<HTMLDivElement>();
const input = createRef<HTMLDivElement>();
const messageBox = createRef<MessageBoxElements>();

/* What the terminal's room is measured from: the view, all of it but the hint, and what stands
   under the terminal. */
export function controlBox(): {
  view: HTMLElement;
  live: HTMLElement;
  input: HTMLElement;
} {
  if (!view.current || !live.current || !input.current)
    throw new Error("the Control view is not on the page");
  return { view: view.current, live: live.current, input: input.current };
}

/* The one owner of the Control view's message box; null while that is not on the page. */
export function controlMessageBox(): MessageBoxElements | null {
  return messageBox.current;
}

export function controlHasFocus(): boolean {
  return !!view.current?.contains(document.activeElement);
}

/* A key the page presses itself says nothing about where the user is. */
function countAsUse(event: Event): void {
  if (event.isTrusted) TerminalStore.terminal.value?.size.used();
}

export function ControlView({
  endReason,
  ...control
}: ControlSnapshot & {
  /** Why the session was not ended, where the view covers the page's notes, or "". */
  endReason: string;
}) {
  const { inputs, ending } = control;
  const sends = inputs.connected && !ending;
  return (
    <section
      class="control"
      id="control"
      aria-label="Control view"
      hidden={!control.shown}
      ref={view}
    >
      {endReason && <EndNote reason={endReason} />}
      <p class="goal" id="control-hint" role="status" hidden={!control.hint}>
        {control.hint}
      </p>
      <div
        class="control-live"
        id="control-live"
        hidden={!control.live}
        ref={live}
        onPointerDownCapture={countAsUse}
        onKeyDownCapture={countAsUse}
      >
        <ControlBar
          state={control.state}
          keys={control.keys}
          beside={control.beside}
          attachName={control.attachName}
        />
        <TerminalFrame />
        <div class="control-input" ref={input}>
          <ImageStatus {...control.status} scrolls={control.statusScrolls} />
          <PendingImages
            images={control.pending}
            place={control.pendingRow}
            sending={inputs.sending}
          />
          <MessageBox
            place="control"
            sid={control.messageSid}
            sender={terminalSender}
            grow={growMessageBox}
            elements={messageBox}
            shown={control.messageBox}
            dropTarget={control.messageDrop}
            takesImages={control.takesImages}
            accept={control.accept}
            ending={ending}
            sends={sends}
            sending={inputs.sending}
            preparing={inputs.preparing}
          />
          <KeyRow shown={control.keyRow} sends={sends} />
        </div>
      </div>
    </section>
  );
}
