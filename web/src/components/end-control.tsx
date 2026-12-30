/* The End session control: the button, the question it asks, and what became of the end. */

import { createRef, Fragment } from "preact";

import { askToEnd, endSession, takeBackEnd } from "../end-session.ts";
import type { EndStage } from "../sessions.ts";
import { hostHeld } from "./host-held.ts";

const actions = createRef<HTMLDivElement>();

export function endControlHasFocus(): boolean {
  return !!actions.current?.contains(document.activeElement);
}

/* While the session is ending there is no button, and the control itself gets the focus. */
export function focusEndControl(): void {
  const control = actions.current;
  (control?.querySelector("button") ?? control)?.focus({ preventScroll: true });
}

export type EndSnapshot = {
  sid: string;
  stage: EndStage;
  title: string;
  /** Why the session was not ended, or "". */
  reason: string;
  /** Whether a pause ends with the session, or is the only thing left to end. */
  pause: "none" | "with" | "only";
};

/* The key gives every change new buttons, so that a second tap meant for the one before cannot
   reach the one in its place. */
export function EndControl({ end }: { end: EndSnapshot | null }) {
  return (
    <div
      class="control-actions"
      id="control-actions"
      tabIndex={-1}
      ref={actions}
    >
      {end && (
        <Fragment
          key={JSON.stringify([
            end.sid,
            end.stage,
            end.title,
            end.reason,
            end.pause,
          ])}
        >
          <EndControlParts {...end} />
        </Fragment>
      )}
    </div>
  );
}

function EndControlParts({ sid, stage, title, reason, pause }: EndSnapshot) {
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
            {...hostHeld()}
          >
            {pause === "only"
              ? `Give up the pause of ${title}?`
              : `End ${title}?`}
          </button>
          <button
            type="button"
            class="btn quiet"
            id="end-cancel"
            onClick={takeBackEnd}
          >
            Cancel
          </button>
        </>
      ) : (
        <button
          type="button"
          class="btn"
          id="end-session"
          aria-describedby={pause === "with" ? "end-says" : undefined}
          onClick={() => askToEnd(sid)}
          {...hostHeld()}
        >
          {pause === "only" ? "Give up the pause" : "End session"}
        </button>
      )}
      {pause === "with" && (
        <p class="entry-says" id="end-says">
          Ends the pause too
        </p>
      )}
    </>
  );
}
