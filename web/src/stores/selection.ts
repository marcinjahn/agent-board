/* The selected session and what of it is shown. */

import { signal } from "@preact/signals";

import type { Item } from "../payloads.ts";
import type { FinishedKey } from "../rules/item-groups.ts";
import type { Place } from "../rules/places.ts";
import type { ShownStartingSession } from "./board.ts";

/* What the page keeps of a starting session from when it is selected until it is left. */
export type StartingShown = {
  session: ShownStartingSession;
  /** Set once it ended. */
  ended: { exitCode: number | null } | null;
  /** Null while its terminal may be connected again, else the terminal state that says why not,
      see terminalState(). */
  over: { line: string; brief: string } | null;
  /** The lookup of its name that is on its way, an empty object known by its identity. */
  asking: object | null;
};

export const sid = signal<string | null>(null);

/* The place the reader is at. Beside the terminal the Overview shows what overviewPlace() makes of
   it. */
export const place = signal<Place>("items");

export const items = signal<Item[]>([]);

/* What is known of the starting session on screen, see shownStarting(). */
export const startingShown = signal<StartingShown | null>(null);

/* The terminal held while its session changes sid, and for how many polls. */
export const held = signal<{ sid: string; polls: number } | null>(null);

/* The earlier sid whose terminal closes without giving the session size up. */
export const handOver = signal<string | null>(null);

export const query = signal("");

/* The search field has the focus, or is about to be given it once it is drawn. */
export const searchFocused = signal(false);

/* The row the keyboard cursor is on, by rowKey(). */
export const cursor = signal<string | null>(null);

/* The folds of finished things, at the end of the items, that are open. */
export const finishedOpen = signal<FinishedKey[]>([]);

/* Those of them that show all they have. */
export const finishedWhole = signal<FinishedKey[]>([]);

export const showEnded = signal(false);

/* The sid whose archiving asks to be confirmed. */
export const confirmArchive = signal<string | null>(null);

/* The sid whose last request to be archived failed. */
export const archiveFailed = signal<string | null>(null);

/* The sid whose last chosen tag was not saved. */
export const tagFailed = signal<string | null>(null);

/* The sids for which a terminal window is being opened. */
export const windowsOpening = signal<Record<string, true>>({});

/* What became of a press for a terminal window. */
export type WindowSaid = {
  sid: string;
  look: "plain" | "notice" | "failure";
  words: string;
  /* The outputs that the words name. */
  names: string[];
};

/* Of the last press, until the next one or until the menu is closed. */
export const windowSaid = signal<WindowSaid | null>(null);
