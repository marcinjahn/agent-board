/* The arrangement of the page. */

import { signal, type Signal } from "@preact/signals";

import type {
  Arrangement,
  ControlParts,
  DividerAction,
  DividerKey,
  DividerValues,
  Keyboard,
  KeyboardUse,
  Measures,
  ShownViews,
} from "../rules/page-layout.ts";

export type HandleId = "sessions-handle" | "divider";

type HandleState = {
  /** Under which the browser stores the width. */
  key: string;
  stored: Signal<number | null>;
  stands: () => boolean;
  /** Null while the part before the handle has no width of its own. */
  shownWidth: () => number | null;
  read: (text: string | null) => number | null;
};

/* What differs between the handles, `Room` being the limits of the part before one. */
export type HandleRules<Room> = HandleState & {
  /** Null while the page is not measured. */
  room: () => Room | null;
  text: (width: number, room: Room) => string;
  clamp: (width: number, room: Room) => number;
  storedWidth: (stored: number | null, room: Room) => number;
  keyAction: (
    event: DividerKey,
    width: number,
    room: Room,
  ) => DividerAction | null;
  values: (width: number, room: Room) => DividerValues;
};

/* A handle between the columns. What depends on the room it has is null while there is none. */
export type ColumnHandle = HandleState & {
  text: (width: number) => string | null;
  clamp: (width: number) => number | null;
  storedWidth: (stored: number | null) => number | null;
  keyAction: (event: DividerKey, width: number) => DividerAction | null;
  values: (width: number) => DividerValues | null;
};

/* The pointer that moves a handle, and where and how wide it began. */
export type HandleDrag = {
  pointer: number;
  startX: number;
  lastX: number;
  startWidth: number;
  /** Lets go of the pointer and of the looks of a drag. */
  release: () => void;
};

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
  overview: true,
  control: false,
  controlRail: false,
  sessionsRail: false,
});

/* Which parts of the page surround the terminal, set by render(). */
export const parts = signal<ControlParts | null>(null);

/* Whether the Control view is the compact one. */
export const compact = signal(false);

/* Whether the Control view keeps its inputs in sight and cuts the terminal to what they leave of
   it. */
export const terminalGivesWay = signal(false);

/* Whether the Control pane of a touch screen has the focus, taken up once the visible viewport is at
   rest, see readViewport(). */
export const controlFocused = signal(false);

/* Whether the session's menu is open. */
export const menuOpen = signal(false);

/* Whether the board's settings are open over the page. */
export const settingsOpen = signal(false);

/* Whether the keyboard shortcuts are open over the page. */
export const shortcutsOpen = signal(false);

/* Whether the view of all usage and of this PC is open over the page. */
export const usageOpen = signal(false);

/* Whether the keyboard leaves too little for the bar. */
export const low = signal(false);

/* Whether the keyboard leaves room only for the part being typed in. */
export const squeezed = signal(false);

/* See PageLayout.shortUpright(). */
export const shortUpright = signal(false);

/* Whether that part is the message box, see updateKeyboard(). */
export const messageFocused = signal(false);

/* What PageLayout.nextKeyboard() returned last, see updateKeyboard(). */
export const keyboard = signal<Keyboard | null>(null);

/* What the keyboard is open for, null while it is closed. */
export const keyboardUse = signal<KeyboardUse | null>(null);

/* The window's width and what the safe areas at its sides take of it, and the height, the offset from
   the top and the scale of the visible viewport. */
export type ViewportMeasures = {
  width: number;
  insets: number;
  height: number;
  top: number;
  scale: number;
};

/* What readViewport() found last. */
export const viewportSeen = signal<ViewportMeasures | null>(null);

/* The timer pending while the width or the height is still changing. */
export const viewportSettling = signal<number | null>(null);

/* The timer pending until the measures are read again without an event. */
export const viewportRereading = signal<number | null>(null);

/* See PageLayout.frameInUse(). */
export const frameInUse = signal(false);

/* See PageLayout.arrangement(). */
export const arrangement = signal<Arrangement>("phone");

/* See PageLayout.allPanesFit(). */
export const fits = signal(false);

/* Both views of the session are shown. */
export const sideBySide = signal(false);

/* The page's measures behind `fits` and the widths of the panes. */
export const measures = signal<Measures | null>(null);

/* The width of the sessions pane, null where there is none. */
export const sessionsWidth = signal<number | null>(null);

/* The Overview half's width beside the Control view, else null. */
export const overviewWidth = signal<number | null>(null);

/* The change of a handle's width going on, see startAdjustment(). It is changed in place. */
export const adjustment = signal<Adjustment | null>(null);
