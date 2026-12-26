/* What the page says above the lists: a change that was not saved, or that the server is gone. */

import { NoticeContent } from "./marks.tsx";

export function Note({ text }: { text: string }) {
  return (
    <p class="note" id="note" role="status" hidden={!text}>
      {text !== "" && <NoticeContent tone="warn">{text}</NoticeContent>}
    </p>
  );
}
