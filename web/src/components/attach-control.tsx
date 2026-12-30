/* The entries of the session's menu that reach its terminal: the command that joins it from another
   terminal, and the one that opens a terminal window for it. */

import { createRef } from "preact";
import { useState } from "preact/hooks";

import { COPIED_MS, copyText } from "../clipboard.ts";
import { openSessionWindow } from "../session-window.ts";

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
            command={"agent-board attach " + attach.name}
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

function CommandToCopy({ command }: { command: string }) {
  const [said, setSaid] = useState<"" | "copied" | "failed">("");
  const copy = () =>
    copyText(command).then(
      () => {
        setSaid("copied");
        setTimeout(() => setSaid(""), COPIED_MS);
      },
      () => setSaid("failed"),
    );
  return (
    <>
      <div class="session-attach" id="session-attach">
        <code>{command}</code>
        <button
          type="button"
          class="btn"
          id="session-attach-copy"
          onClick={() => void copy()}
        >
          {said === "copied" ? "Copied" : "Copy"}
        </button>
      </div>
      {said === "failed" && (
        <span class="pause-reason" role="alert">
          The command could not be copied to the clipboard.
        </span>
      )}
    </>
  );
}
