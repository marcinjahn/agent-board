/* The rules of a pending change: what the user did to an item that the board does not show yet. The
   page draws the item as the change leaves it, from the press until a board that has the change is
   drawn or the change is refused. */

import type { Item } from "../payloads.ts";

/** What is written to an item, as the server takes it. */
export type Patch =
  | { done: boolean }
  | { answer: string }
  | { close: true }
  | { sendAgain: true };

export type PendingChange = {
  patch: Patch;
  /** When it was made. */
  at: string;
  /** The number of the last board read started when the write was answered, or null before that. */
  answeredAt: number | null;
};

/* The note the server gives a decision the user closes without an answer. */
const CLOSED_BY_USER = "closed by the user";

/** The item as the change leaves it, which is what the server stores of it. */
export function changed(item: Item, { patch, at }: PendingChange): Item {
  const undelivered: Item = { ...item };
  delete undelivered.pending;
  delete undelivered.typed;
  if ("close" in patch)
    return {
      ...undelivered,
      ...(item.typed === "delivered" && { typed: item.typed }),
      ...(item.kind === "decision" && { note: CLOSED_BY_USER }),
      status: "done",
      resolvedAt: at,
      updatedAt: at,
    };
  if ("sendAgain" in patch) return { ...undelivered, pending: true };
  if ("done" in patch && !patch.done)
    return { ...undelivered, user: { done: false } };
  return { ...undelivered, user: { ...patch, at }, pending: true };
}

/** Whether the board of this read ends the change. A read that was under way when the write was
 * answered may have been taken before it, so only one started later is known to have the change. */
export function endedBy(
  { answeredAt }: Pick<PendingChange, "answeredAt">,
  read: number,
): boolean {
  return answeredAt !== null && read > answeredAt;
}
