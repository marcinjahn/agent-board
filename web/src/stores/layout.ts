/* The arrangement of the page. */

import { signal, type Signal } from "@preact/signals";

import type {
  Arrangement,
  ControlParts,
  DividerAction,
  DividerKey,
  DividerValues,
  Halves,
  Keyboard,
  Limits,
  Measures,
  SessionsRoom,
  ShownViews,
} from "../rules/page-layout.ts";

/* A handle between the columns, `Room` being the limits of the part before it. */
type Handle<Room extends Limits> = {
  id: string;
  /** Under which the browser stores the width. */
  key: string;
  stored: Signal<number | null>;
  stands: () => boolean;
  shownWidth: () => number | null;
  limits: () => Room | null;
  read: (text: string | null) => number | null;
  text: (width: number, room: Room) => string;
  clamp: (width: number, room: Room) => number;
  storedWidth: (stored: number | null, room: Room) => number;
  keyAction: (event: DividerKey, width: number, room: Room) => DividerAction | null;
  values: (width: number, room: Room) => DividerValues;
};

export type ColumnHandle = Handle<SessionsRoom> | Handle<Halves>;

/* The pointer that moves a handle, and where and how wide it began. */
export type HandleDrag = { pointer: number; startX: number; lastX: number; startWidth: number };

export type Adjustment = {
  handle: ColumnHandle;
  from: number;
  /** What the user's last step asked for. */
  width: number;
  /** That width as it is stored, worked out in the window it was chosen in. */
  text: string | null;
  /** The last step went back to nothing stored. */
  reset: boolean;
  /** Another page stored a width. */
  storedMeanwhile: boolean;
  /** A step has counted as using the page. */
  counted: boolean;
  drag: HandleDrag | null;
  /** The codes of the handle's keys that are held, without a drag. */
  keysDown: string[];
  /** Ends the adjustment made with keys, once none has been held for a while. */
  endTimer: number;
};

/* Whether the last render saw a fine pointer. */
export const fine = signal(false);

/* What render() chose to show. */
export const shown = signal<ShownViews>({
  decisions: true,
  control: false,
  rail: false,
  switcher: false,
});

/* Which parts of the page surround the terminal, set by render(). */
export const parts = signal<ControlParts | null>(null);

/* Whether the Control view is the compact one. */
export const compact = signal(false);

/* Whether the sessions page is open. */
export const pageOpen = signal(false);

/* Whether the bar's session menu is open. */
export const menuOpen = signal(false);

/* Whether the keyboard leaves too little for the bar. */
export const low = signal(false);

/* Whether the keyboard leaves room only for the part being typed in. */
export const squeezed = signal(false);

/* Whether that part is the message box, see updateKeyboard(). */
export const messageFocused = signal(false);

/* What PageLayout.nextKeyboard() returned last, see updateKeyboard(). */
export const keyboard = signal<Keyboard | null>(null);

/* The size updateKeyboard() saw last. */
export const viewportSeen = signal<{ width: number; height: number } | null>(null);

/* The timer pending while that size is still changing. */
export const viewportSettling = signal<number | null>(null);

/* The window width the side-by-side layout needs. */
export const needed = signal<number | null>(null);

/* See PageLayout.arrangement(). */
export const arrangement = signal<Arrangement>("phone");

/* Both views of the session are shown. */
export const sideBySide = signal(false);

/* The page's measures behind `needed`, see PageLayout.sideBySideWidth(). The width of the sessions
   list joins them in sizeColumns(). */
export const measures = signal<Partial<Measures> | null>(null);

/* The sessions list's width on screen, null where there is no list. */
export const sessionsWidth = signal<number | null>(null);

/* The Decisions half's width beside the Control view or its rail, else null. */
export const decisionsWidth = signal<number | null>(null);

/* The change of a handle's width going on, see startAdjustment(). It is changed in place. */
export const adjustment = signal<Adjustment | null>(null);

/* Set once the user folds or unfolds the keyboard shortcuts, which then stay as left. */
export const keyHintsChosen = signal(false);
