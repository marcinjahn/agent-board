/* The entries of the session's menu that reach its terminal: the command that joins it from another
   terminal, and the one that opens a terminal window for it. */

import { createRef } from "preact";

import { openSessionWindow } from "../session-window.ts";
import { CommandToCopy } from "./command-to-copy.tsx";

export type AttachSnapshot = {
  sid: string;
  /** What `agent-board attach` takes. */
  name: string;
  /** A window is being opened, so another press would do nothing. */
  underWay: boolean;
  /** Why the last press opened no window, or "". */
  failed: string;
};

const actions = createRef<HTMLDivElement>();

/* Leaves the focus where it is when one of the entries has it. */
export function focusAttachControl(): boolean {
  if (actions.current?.contains(document.activeElement)) return true;
  const button = actions.current?.querySelector("button");
  button?.focus({ preventScroll: true });
  return !!button;
}

export function AttachControl({ attach }: { attach: AttachSnapshot | null }) {
  return (
    <div class="control-actions" id="attach-actions" ref={actions}>
      {attach && (
        <>
          <CommandToCopy
            key={attach.sid}
            id="session-attach"
            buttonId="session-attach-copy"
            name={attach.name}
          />
          <button
            type="button"
            class="btn"
            id="session-window"
            aria-disabled={attach.underWay ? "true" : undefined}
            onClick={() => {
              if (!attach.underWay) void openSessionWindow(attach.sid);
            }}
          >
            Open a terminal window
          </button>
          {attach.failed && (
            <span class="pause-reason" role="alert">
              {attach.failed}
            </span>
          )}
        </>
      )}
    </div>
  );
}
