/* Where a tap on a notification of a session takes the reader. */

import type { View } from "./page-layout.ts";
import * as SessionFollow from "./session-follow.ts";

/* What a notification says it is about. */
export type TappedNotice = {
  /** A session, or the word that stands for the deploys in the address. */
  sid: string;
  view: View | null;
  /** An item of the session, or an entry of the deploys. */
  item: string | null;
};

export type Landing = {
  sid: string;
  /** Null for the one remembered for the session. */
  view: View | null;
  /** Where the lists are scrolled to: an item, or their top without one. Null leaves them. */
  jump: { item: string | null } | null;
};

type Input = {
  notice: TappedNotice;
  readerMoved: boolean;
  sessions: { id: string }[];
  /** The new ids of sessions that go on under another. */
  moved: unknown;
  /** The ids of the items of a session that wait for the user or are reports to read, and are on
      its page. */
  waiting: (sid: string) => string[];
  hasControl: (sid: string) => boolean;
};

/* Null when the session is no longer there. */
export function landingOf({
  notice,
  readerMoved,
  sessions,
  moved,
  waiting,
  hasControl,
}: Input): Landing | null {
  const sid = sessions.some(({ id }) => id === notice.sid)
    ? notice.sid
    : SessionFollow.target(notice.sid, sessions, moved);
  if (sid === null) return null;
  const { item } = notice;
  if (item === null)
    return { sid, view: hasControl(sid) ? notice.view : null, jump: null };
  const jump = readerMoved
    ? null
    : { item: waiting(sid).includes(item) ? item : null };
  return { sid, view: "overview", jump };
}
