/* What was drawn last. These values belong to the page's own drawing, and nothing else reads
   them. */

import { signal } from "@preact/signals";

import type { ListsSnapshot } from "../overview-lists.ts";

/* The lists on the page to be seen; null without any. */
export const lists = signal<ListsSnapshot | null>(null);

/* The lists that the page keeps out of sight, as they were drawn last; null without any. */
export const hiddenLists = signal<ListsSnapshot | null>(null);

/* The sid the page was last drawn for. */
export const drawnSid = signal<string | null>(null);

/* What the last correction left, where, and in which lists by their `shownAs`. */
export const placeRest = signal<{
  distance: number;
  scroll: number;
  shownAs: number;
}>({
  distance: 0,
  scroll: 0,
  shownAs: 0,
});

/* Where the lists were when they went off the page, see settlePlace(). */
export const placeLeft = signal<{
  sid: string;
  key: string;
  offset: number;
} | null>(null);

/* A redraw was put off, see requestRedraw(). */
export const renderDeferred = signal(false);

/* The mouse is pressed on a control, see SessionFollow.pressed(). */
export const pressed = signal(false);

/* How far the list of sessions was scrolled when it was last on screen. */
export const listTop = signal(0);

/* The session whose row the list was last moved to; null has the list move to the selected one. */
export const listSid = signal<string | null>(null);
