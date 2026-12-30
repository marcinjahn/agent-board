/* The entry of the session's menu that copies the session's id, with the id under it. */

import { createRef } from "preact";

import { useCopy } from "./copy-state.ts";

const actions = createRef<HTMLDivElement>();

export function sessionIdControlHasFocus(): boolean {
  return !!actions.current?.contains(document.activeElement);
}

/* Leaves the focus where it is when the entry has it. */
export function focusSessionIdControl(): boolean {
  if (sessionIdControlHasFocus()) return true;
  const button = actions.current?.querySelector("button");
  button?.focus({ preventScroll: true });
  return !!button;
}

export function SessionIdControl({ sessionId }: { sessionId: string | null }) {
  return (
    <div class="control-actions" id="session-id-actions" ref={actions}>
      {sessionId && <CopySessionId key={sessionId} sessionId={sessionId} />}
    </div>
  );
}

function CopySessionId({ sessionId }: { sessionId: string }) {
  const [said, copy] = useCopy(sessionId);
  return (
    <>
      <button
        type="button"
        class="btn"
        id="copy-session-id"
        onClick={(event) => {
          /* A press on iOS does not focus a button. */
          event.currentTarget.focus({ preventScroll: true });
          copy();
        }}
      >
        {said === "copied" ? "Copied" : "Copy session ID"}
      </button>
      <code class="menu-session-id">{sessionId}</code>
      {said === "failed" && (
        <span class="pause-reason" role="alert">
          Could not be copied. Select the id above.
        </span>
      )}
    </>
  );
}
