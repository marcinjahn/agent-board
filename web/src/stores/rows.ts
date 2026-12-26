/* What the user has begun, copied or folded in the rows. The records are by
   SessionFollow.itemKey(). */

import { signal } from "@preact/signals";

/* The items with a change on its way to the board. */
export const writing = signal<Record<string, true>>({});

/* The answers typed and not yet saved. */
export const drafts = signal<Record<string, string>>({});

/* The items whose answer is being changed. */
export const editing = signal<Record<string, true>>({});

/* The copy control used last, while it reads "Copied". It is known by its identity. */
export const copied = signal<{ sid: string; key: string } | null>(null);

/* The advice to copy an answer, see dropCopyAdvice(). */
export const copyAdvice = signal<{ form: HTMLElement; text: string } | null>(null);

/* Whether the frame of the items is folded, see foldItems(). */
export const itemsFolded = signal(false);

/* The items folded to their title line. */
export const folded = signal<Record<string, true>>({});
