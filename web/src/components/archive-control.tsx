/* The Archive session control: the button, the question it asks, and why it was not archived. */

import { createRef, Fragment } from "preact";

import { archive, askToArchive, keepSession } from "../board-changes.ts";
import { sessionOf } from "../sessions.ts";
import { hostHeld } from "./host-held.ts";

const actions = createRef<HTMLDivElement>();

export function archiveControlHasFocus(): boolean {
  return !!actions.current?.contains(document.activeElement);
}

/* Says whether there is a button to give the focus to. */
export function focusArchiveControl(): boolean {
  const button = actions.current?.querySelector("button");
  button?.focus({ preventScroll: true });
  return !!button;
}

export type ArchiveSnapshot = {
  sid: string;
  /** The question is asked. */
  confirming: boolean;
  /** The session was asked to be archived and was not. */
  failed: boolean;
};

/* The key gives the question new buttons, so that a second tap meant for the one before cannot
   reach the one in its place. */
export function ArchiveControl({
  archive: shown,
}: {
  archive: ArchiveSnapshot | null;
}) {
  return (
    <div class="control-actions" id="archive-actions" ref={actions}>
      {shown && (
        <>
          <Fragment key={JSON.stringify([shown.sid, shown.confirming])}>
            <ArchiveButtons {...shown} />
          </Fragment>
          {shown.failed && (
            <span key="failed" class="archive-reason" role="alert">
              Could not archive this session. Try again.
            </span>
          )}
        </>
      )}
    </div>
  );
}

/* The buttons are for the session they were drawn for: while a redraw is held back another one may
   be selected. */
function ArchiveButtons({ sid, confirming }: ArchiveSnapshot) {
  if (!confirming)
    return (
      <button
        type="button"
        class="btn"
        id="archive"
        onClick={() => askToArchive(sid)}
        {...hostHeld()}
      >
        Archive session
      </button>
    );
  return (
    <>
      <button
        type="button"
        class="btn quiet"
        id="archive-keep"
        onClick={keepSession}
      >
        Keep
      </button>
      <button
        type="button"
        class="btn quiet danger"
        id="archive-confirm"
        onClick={() => {
          if (sessionOf(sid)) archive(sid);
        }}
        {...hostHeld()}
      >
        Archive this session
      </button>
    </>
  );
}
