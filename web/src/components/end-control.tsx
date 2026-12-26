/* The End session control: the button, the question it asks, and what became of the end. */

import { createRef, Fragment } from "preact";

import { askToEnd, endSession, takeBackEnd } from "../end-session.ts";
import type { EndStage } from "../sessions.ts";

const actions = createRef<HTMLDivElement>();

export function endControlHasFocus(): boolean {
  return !!actions.current?.contains(document.activeElement);
}

export function focusEndControl(): void {
  actions.current?.querySelector("button")?.focus({ preventScroll: true });
}

export type EndSnapshot = {
  sid: string;
  stage: EndStage;
  title: string;
  /** Why the session was not ended, or "". */
  reason: string;
};

/* The key gives every change new buttons, so that a second tap meant for the one before cannot
   reach the one in its place. */
export function EndControl({ end }: { end: EndSnapshot | null }) {
  return (
    <div class="control-actions" id="control-actions" ref={actions}>
      {end && (
        <Fragment key={JSON.stringify([end.sid, end.stage, end.title, end.reason])}>
          <EndControlParts {...end} />
        </Fragment>
      )}
    </div>
  );
}

function EndControlParts({ sid, stage, title, reason }: EndSnapshot) {
  if (stage === "ending")
    return (
      <span class="end-status" role="status">
        Ending…
      </span>
    );
  return (
    <>
      {reason && (
        <span class="end-reason" role="status">
          {reason}
        </span>
      )}
      {stage === "confirming" ? (
        <>
          <button
            type="button"
            class="btn quiet danger"
            id="end-confirm"
            onClick={() => endSession(sid)}
          >
            {`End ${title}?`}
          </button>
          <button type="button" class="btn quiet" id="end-cancel" onClick={takeBackEnd}>
            Cancel
          </button>
        </>
      ) : (
        <button type="button" class="btn" id="end-session" onClick={() => askToEnd(sid)}>
          End session
        </button>
      )}
    </>
  );
}
