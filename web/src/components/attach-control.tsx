/* The entries of the session's menu that reach its terminal: the command that joins it from another
   terminal, and the one that opens a terminal window for it. */

import { createRef } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { openSessionWindow, splitAtNames } from "../session-window.ts";
import type { WindowSaid } from "../stores/selection.ts";
import { CommandToCopy } from "./command-to-copy.tsx";
import { hostHeld } from "./host-held.ts";

export type AttachSnapshot = {
  sid: string;
  /** What `agent-board attach` takes. */
  name: string;
  /** A window is being opened, so another press would do nothing. */
  underWay: boolean;
  /** What became of the last press. */
  said: WindowSaid | null;
};

const actions = createRef<HTMLDivElement>();

/* Leaves the focus where it is when one of the entries has it. */
export function focusAttachControl(): boolean {
  if (actions.current?.contains(document.activeElement)) return true;
  const button = actions.current?.querySelector("button");
  button?.focus({ preventScroll: true });
  return !!button;
}

function WindowLine({
  underWay,
  said,
}: Pick<AttachSnapshot, "underWay" | "said">) {
  const words = underWay ? "Opening a window on the desktop…" : said?.words;
  const line = useRef<HTMLParagraphElement>(null);
  /* The entry can stand at the lower edge of what scrolls, with the line below it. */
  useLayoutEffect(() => {
    line.current?.scrollIntoView({ block: "nearest" });
  }, [words]);
  if (!words) return null;
  if (!underWay && said?.look === "failure")
    return (
      <span
        key="failure"
        ref={line}
        class="pause-reason window-line"
        role="alert"
      >
        {words}
      </span>
    );
  return (
    <p
      key="says"
      ref={line}
      class={
        "entry-says window-line" + (said?.look === "notice" ? " notice" : "")
      }
      role="status"
    >
      {splitAtNames(words, said?.names ?? []).map((part, index) =>
        index % 2 ? <span class="output-name">{part}</span> : part,
      )}
    </p>
  );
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
            onClick={(event) => {
              /* By hand, because iOS gives a tapped button none. */
              event.currentTarget.focus({ preventScroll: true });
              if (!attach.underWay) void openSessionWindow(attach.sid);
            }}
            {...hostHeld()}
          >
            Open a window on the desktop
          </button>
          <WindowLine underWay={attach.underWay} said={attach.said} />
        </>
      )}
    </div>
  );
}
