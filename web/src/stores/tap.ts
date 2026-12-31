/* A tap on a notification, from when it reaches the page until its item has been shown. */

import { signal } from "@preact/signals";

import type { TappedNotice } from "../rules/tapped-notice.ts";

export type AwaitedTap = {
  notice: TappedNotice;
  /** The page's address named it, and says itself what is shown without its session. */
  byAddress: boolean;
  /** The reader has scrolled or typed since. */
  readerMoved: boolean;
};

/* The tap that waits for the board to be read; going to a session by hand ends the wait. */
export const awaited = signal<AwaitedTap | null>(null);

/* Where the draw under way takes the reader, see settlePlace(): to the row with this key, or to
   the top without one. */
export const landing = signal<{ sid: string; key: string | null } | null>(null);

export type PointedRow = {
  key: string;
  /** The mark has been taken off and is fading out. */
  fading?: true;
};

/* The row the reader was just taken to, while it is marked. It is known by its identity. */
export const pointedAt = signal<PointedRow | null>(null);
