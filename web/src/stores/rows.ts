/* What the user has begun, copied or folded in the rows. The records are by
   SessionFollow.itemKey(). */

import { signal } from "@preact/signals";

import type { ItemRef } from "../item-place.ts";
import type { PendingChange } from "../rules/pending-change.ts";
import type { ReadReport } from "../rules/read-reports.ts";

export type Unsaved = { text: string; beside: boolean; mark: string };

/* The changes of items that the board on the page does not have yet, see itemsShown(). */
export const pending = signal<Record<string, PendingChange>>({});

/* The answers typed and not yet saved. */
export const drafts = signal<Record<string, string>>({});

/* The items whose answer is being changed. */
export const editing = signal<Record<string, true>>({});

/* The copy control used last, by the key of its row and its own, while it reads "Copied". It is known
   by its identity. */
export const copied = signal<{ row: string; key: string } | null>(null);

/* The advice to copy an answer, see dropCopyAdvice(). */
export const copyAdvice = signal<{ of: ItemRef; text: string } | null>(null);

/* Why a change of an item was not saved. It stands in the row for as long as the row is drawn as it
   was then, by its `mark`: `beside` the button pressed or, where there is one, at the answer field. */
export const unsaved = signal<Record<string, Unsaved>>({});

/* Whether the frame of the items is folded, see changeItemsFold(). */
export const itemsFolded = signal(false);

/* Whether the frame of the unread reports is folded. */
export const reportsFolded = signal(false);

/* The items folded to their title line. */
export const folded = signal<Record<string, true>>({});

/* The unread reports shown in full length. */
export const wholeReports = signal<Record<string, true>>({});

/* The reports among the finished items that the user has opened, see heldReport(). */
export const readReports = signal<Record<string, ReadReport>>({});

/* By sid, the notices of a start that the user dismissed and the board on the page may still have. */
export const noticesDismissed = signal<Record<string, true>>({});
