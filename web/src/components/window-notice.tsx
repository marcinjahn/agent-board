/* What the server says of how the session's terminal was started. */

import { useRef } from "preact/hooks";

import { dismissWindowNotice } from "../board-changes.ts";
import type { WindowNotice } from "../overview-lists.ts";
import { hostHeld } from "./host-held.ts";
import { useTrackedRow } from "./tracked-row.ts";

export function WindowNoticeLine({
  sid,
  notice,
}: {
  sid: string;
  notice: WindowNotice;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useTrackedRow(ref, notice.key);
  return (
    <div class="window-notice" ref={ref}>
      <p>{notice.text}</p>
      <button
        class="btn quiet small"
        type="button"
        id="window-notice-dismiss"
        aria-label="Dismiss the notice about this session's start"
        onClick={() => dismissWindowNotice(sid)}
        {...hostHeld()}
      >
        Dismiss
      </button>
    </div>
  );
}
