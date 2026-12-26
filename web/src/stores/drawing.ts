/* What the page script drew last. These values belong to its own drawing, and nothing else reads
   them. */

import { signal } from "@preact/signals";

import type { Item } from "../payloads.ts";
import type { Step } from "../rules/list-update.ts";

/* A child of a drawn list, as drawnChild() records it. */
export type DrawnChild = {
  key: string;
  mark: string;
  item: Item | undefined;
  isRow: boolean | undefined;
  el: HTMLElement;
  /** Holds the element's own children, where it has any. */
  list: Element | null;
  children: DrawnChild[] | null;
};

export type DrawnColumn = { el: HTMLElement; list: HTMLElement; children: DrawnChild[] };

export type DrawnLists = { sid: string; columns: DrawnColumn[] };

export const shownTabs = signal("");

/* The record of the session list, as updateChildren() keeps it. It is changed in place. */
export const tabsDrawn = signal<DrawnChild[]>([]);

/* The mark of the header on the page, see updateHeader(); "" for an empty one. */
export const headerMark = signal("");

/* The lists on the page, see updateLists(); null without any. They are changed in place and known
   by their identity. */
export const lists = signal<DrawnLists | null>(null);

/* The sid the page was last drawn for. */
export const drawnSid = signal<string | null>(null);

/* The steps of rows taken within keepPlace(), which adds to them in place; null outside of it. */
export const placeSteps = signal<Step[] | null>(null);

/* What the last correction left, and where. Its `lists` are the drawn ones themselves. */
export const placeRest = signal<{ distance: number; scroll: number; lists: DrawnLists | null }>({
  distance: 0,
  scroll: 0,
  lists: null,
});

/* Where the lists were when they went off the page, see leavePlace(). */
export const placeLeft = signal<{ sid: string; key: string; offset: number } | null>(null);

/* What the rail in its place shows of the session's state. */
export const railShown = signal("");

/* What the bar's view switch shows now. */
export const barViewsShown = signal("");

/* What the marks and counts of the bar's title show now. */
export const barShown = signal("");

/* Whether the shortcuts shown name the one into the terminal. */
export const keyHintsTerminal = signal<boolean | null>(null);

/* A redraw was put off, see requestRender(). */
export const renderDeferred = signal(false);

/* The mouse is pressed on a control, see SessionFollow.pressed(). */
export const pressed = signal(false);

export const listSid = signal<string | null>(null);

export const shownCount = signal(0);

export const shownNotify = signal("");

/* What the End session control shows now. */
export const endShown = signal("");

/* Whether the End session control shows "Ending…". */
export const endingShown = signal(false);
