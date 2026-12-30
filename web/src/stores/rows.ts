/* What the user has begun or copied in the rows, and what the page has noted of them. The records are
   by SessionFollow.itemKey(). */

import { signal } from "@preact/signals";

import type { ItemRef } from "../item-place.ts";
import type { PendingChange } from "../rules/pending-change.ts";
import type { ReadReport } from "../rules/read-reports.ts";
import type { SessionTag } from "../rules/session-tag.ts";

export type Unsaved = { text: string; mark: string };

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

/* Why a change of an item was not saved. It is said for as long as the row is drawn as it was then,
   by its `mark`. */
export const unsaved = signal<Record<string, Unsaved>>({});

/* The open items whose answer or tick the session has taken back, see noteAskedAgain(). */
export const askedAgain = signal<Record<string, true>>({});

/* The reports among the finished items that the user has opened, see heldReport(). */
export const readReports = signal<Record<string, ReadReport>>({});

/* By sid, the notices of a start that the user dismissed and the board on the page may still have. */
export const noticesDismissed = signal<Record<string, true>>({});

/* By sid, the tags that the board on the page does not have yet, see tagShown(). `answeredAt` is null
   exactly while a write for the session is under way. */
export const pendingTags = signal<
  Record<string, { tag: SessionTag | null } & Pick<PendingChange, "answeredAt">>
>({});

/* By sid, as pendingTags, whether the user silenced the session and when. See withSilenceShown(). */
export const pendingSilences = signal<
  Record<
    string,
    { silenced: boolean } & Pick<PendingChange, "at" | "answeredAt">
  >
>({});
