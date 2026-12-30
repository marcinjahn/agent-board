/* The command that joins a session from another terminal, with the button that copies it. */

import type { ComponentChildren } from "preact";

import { useCopy } from "./copy-state.ts";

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
  const command = `agent-board attach ${name}`;
  const [said, copy] = useCopy(command);
  return (
    <>
      <div class="command-to-copy" id={id}>
        <span class="command-said">
          <code>{command}</code>
          {children}
        </span>
        <button type="button" class="btn" id={buttonId} onClick={copy}>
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
