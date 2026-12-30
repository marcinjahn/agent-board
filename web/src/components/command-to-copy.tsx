/* The command that joins a session from another terminal, with the button that copies it. */

import type { ComponentChildren } from "preact";
import { useState } from "preact/hooks";

import { COPIED_MS, copyText } from "../clipboard.ts";

export function CommandToCopy({
  id,
  buttonId,
  name,
  children,
}: {
  id: string;
  buttonId: string;
  /** What `agent-board attach` takes. */
  name: string;
  /** The words that follow the command, if any. */
  children?: ComponentChildren;
}) {
  const [said, setSaid] = useState<"" | "copied" | "failed">("");
  const command = `agent-board attach ${name}`;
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
      <div class="command-to-copy" id={id}>
        <span class="command-said">
          <code>{command}</code>
          {children}
        </span>
        <button
          type="button"
          class="btn"
          id={buttonId}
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
