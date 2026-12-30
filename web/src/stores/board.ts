/* What was last read from the board server about its sessions, and how the reading goes. */

import { signal } from "@preact/signals";

import type { BoardReply, Item, Session } from "../payloads.ts";
import type { ViewModule } from "../views.ts";

/* A starting session in the shape the Control view takes a session in. */
export type ShownStartingSession = {
  id: string;
  displayedTitle: string;
  starting: true;
  live: true;
  controllable: true;
  directory: string;
  /** No terminal window shows it, so the page says how to join it from a terminal. */
  withoutWindow?: true;
};

/* A session whose board the server could not read. */
export type UnreadableSession = {
  id: string;
  displayedTitle: string;
  live: boolean;
  unreadable: string;
  items: [];
};

/* `askedFor` is the stamp of the summary while the detail counts as that summary's, else null. */
export type DetailRequest = {
  sid: string;
  view: ViewModule;
  askedFor: string | null;
};

export type HeldDetail = DetailRequest & { detail: { stamp: string } };

/* "kept" while the page draws the kept board, before the first answer of the host. It is no read:
   nothing is asked, stored, notified or changed in the address on the strength of it. */
export const phase = signal<"loading" | "kept" | "ready">("loading");

/* The last read of the board failed. */
export const offline = signal(false);

/* When the board was last read, in ms, null before the first time. The kept board does not count. */
export const lastRead = signal<number | null>(null);

/* What the page says above the lists; "" for nothing. */
export const note = signal("");

export const shownBoard = signal("");

/* Counts the reads of the board, in the order they were asked for. */
export const reads = signal(0);

/* The number of the read shownBoard came with. */
export const shownRead = signal(0);

export const polling = signal(false);

export const sessions = signal<(Session | UnreadableSession)[]>([]);

/* The starting sessions, in the shape startingSession() gives them. */
export const starting = signal<ShownStartingSession[]>([]);

/* An earlier sid to the sid its session went on under. */
export const moved = signal<BoardReply["moved"]>({});

export const itemsBy = signal<Record<string, Item[]>>({});

/* The path or name of the board's own program, as the board gives it. */
export const command = signal("");

/* The board's limits for images, if it takes any. */
export const images = signal<BoardReply["images"] | null>(null);

/* By viewKey(), see askForDetail(). */
export const details = signal<Record<string, HeldDetail>>(Object.create(null));

/* The request for a detail that is on its way. */
export const detailRequest = signal<DetailRequest | null>(null);

/* viewKey() to true where one failed since the last poll. */
export const detailsFailed = signal<Record<string, true>>(Object.create(null));

/* By viewKey(), why the last request for its detail failed, until one succeeds. */
export const detailFailures = signal<Record<string, string>>(
  Object.create(null),
);
