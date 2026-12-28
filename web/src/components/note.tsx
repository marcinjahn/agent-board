/* What the page says above the lists: a change that was not saved, or that the server is gone; and
   why the session on screen was not ended. */

import { NoticeContent } from "./marks.tsx";

export function Note({ text }: { text: string }) {
  return (
    <p class="note" id="note" role="status" hidden={!text}>
      {text !== "" && <NoticeContent tone="warn">{text}</NoticeContent>}
    </p>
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
