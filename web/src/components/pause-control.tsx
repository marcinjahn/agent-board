/* The entries of the session's menu that pause, resume and silence it. */

import { createRef, Fragment } from "preact";

import { hostReached } from "../host-reached.ts";
import {
  openResumeSheet,
  pauseSession,
  resumeSession,
  setSilenced,
} from "../session-pausing.ts";
import { hostHeld } from "./host-held.ts";

export type PauseEntry = "pause" | "force" | "resume" | "resume-in";

export type PauseSnapshot = {
  sid: string;
  entries: PauseEntry[];
  /** A press is on its way, so another would do nothing. */
  underWay: boolean;
  /** Why the session cannot be paused, or "". */
  why: string;
  /** Why the last press was refused, or "". */
  failed: string;
  /** Null where the session cannot be silenced. */
  silence: { silenced: boolean; failed: string } | null;
};

const actions = createRef<HTMLDivElement>();

export function pauseControlHasFocus(): boolean {
  return !!actions.current?.contains(document.activeElement);
}

/* Leaves the focus where it is when one of the entries has it. */
export function focusPauseControl(): boolean {
  if (pauseControlHasFocus()) return true;
  const button = actions.current?.querySelector("button");
  button?.focus({ preventScroll: true });
  return !!button;
}

function EntryButton({
  id,
  label,
  underWay,
  describedBy,
  press,
}: {
  id: string;
  label: string;
  underWay: boolean;
  describedBy?: string;
  press: () => void;
}) {
  return (
    <button
      type="button"
      class="btn"
      id={id}
      aria-disabled={underWay ? "true" : undefined}
      aria-describedby={describedBy}
      onClick={() => {
        if (!underWay && hostReached()) press();
      }}
      {...hostHeld()}
    >
      {label}
    </button>
  );
}

function Entry({
  entry,
  pause: { sid, underWay },
  onPressed,
}: {
  entry: PauseEntry;
  pause: PauseSnapshot;
  onPressed: () => void;
}) {
  const closing = (action: () => void) => () => {
    onPressed();
    action();
  };
  switch (entry) {
    case "pause":
      return (
        <EntryButton
          id="session-pause"
          label="Pause"
          underWay={underWay}
          press={closing(() => void pauseSession(sid, false))}
        />
      );
    case "force":
      return (
        <>
          <EntryButton
            id="session-force-pause"
            label="Force pause"
            underWay={underWay}
            describedBy="force-pause-says"
            press={closing(() => void pauseSession(sid, true))}
          />
          <p class="entry-says" id="force-pause-says">
            Tells the session to wrap up now instead of finishing what it has in
            hand. It reads this when its running step ends.
          </p>
        </>
      );
    case "resume":
      return (
        <EntryButton
          id="session-resume"
          label="Resume"
          underWay={underWay}
          press={closing(() => void resumeSession(sid))}
        />
      );
    case "resume-in":
      /* The sheet closes the menu itself and takes over its entry in the history. */
      return (
        <EntryButton
          id="session-resume-in"
          label="Resume in…"
          underWay={underWay}
          press={() => openResumeSheet(sid)}
        />
      );
  }
}

/* `onPressed` closes the menu. Silencing leaves it open. */
export function PauseControl({
  pause,
  onPressed,
}: {
  pause: PauseSnapshot | null;
  onPressed: () => void;
}) {
  return (
    <div class="control-actions" id="pause-actions" ref={actions}>
      {pause && (
        <>
          {/* Changed entries are new buttons, so that a second tap cannot hit another one. */}
          <Fragment key={JSON.stringify([pause.sid, pause.entries])}>
            {pause.entries.map((entry) => (
              <Entry
                key={entry}
                entry={entry}
                pause={pause}
                onPressed={onPressed}
              />
            ))}
          </Fragment>
          {pause.why && (
            <p key="why" class="entry-says">
              {pause.why}
            </p>
          )}
          {pause.failed && (
            <span key="failed" class="pause-reason" role="alert">
              {pause.failed}
            </span>
          )}
          {pause.silence && (
            <SilenceButton
              key={"silence " + pause.sid}
              sid={pause.sid}
              {...pause.silence}
            />
          )}
        </>
      )}
    </div>
  );
}

function SilenceButton({
  sid,
  silenced,
  failed,
}: {
  sid: string;
  silenced: boolean;
  failed: string;
}) {
  return (
    <>
      <button
        type="button"
        class="btn"
        id="session-silence"
        onClick={(event) => {
          /* A press on iOS does not focus a button. */
          event.currentTarget.focus({ preventScroll: true });
          setSilenced(sid, !silenced);
        }}
        {...hostHeld()}
      >
        {silenced ? "Unsilence" : "Silence"}
      </button>
      {failed && (
        <span class="pause-reason" role="alert">
          {failed}
        </span>
      )}
    </>
  );
}
