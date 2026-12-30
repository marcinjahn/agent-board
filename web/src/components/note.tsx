/* What the page says above the lists: a change that was not saved, or that the server is gone; and
   why the session on screen was not ended. */

import { Fragment } from "preact";

import { AWAY_NOTE, AWAY_WORDS, START_ARGUMENTS } from "../rules/host-away.ts";
import { NoticeContent } from "./marks.tsx";

export function Note({ text }: { text: string }) {
  return (
    <p class="note" id="note" role="status" hidden={!text}>
      {text !== "" && (
        <NoticeContent tone="warn">
          {text === AWAY_NOTE ? <AwayNote /> : text}
        </NoticeContent>
      )}
    </p>
  );
}

function AwayNote() {
  return (
    <>
      {AWAY_WORDS}
      <code>
        {START_ARGUMENTS.map((argument, at) => (
          <Fragment key={argument}>
            {at > 0 && " "}
            <span>{argument}</span>
          </Fragment>
        ))}
      </code>
    </>
  );
}

/* It is apart from the other, which a read of the board takes back. */
export function EndNote({ reason }: { reason: string }) {
  return (
    <p class="note bad" id="end-note" role="status" hidden={!reason}>
      {reason !== "" && <NoticeContent tone="bad">{reason}</NoticeContent>}
    </p>
  );
}
