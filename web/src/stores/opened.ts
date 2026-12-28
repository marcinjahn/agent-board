/* The row of the Overview that is open by itself, in a sheet. */

import { signal } from "@preact/signals";

export type OpenedRow = {
  sid: string;
  /** An item, or a phase or a task of the initiative. */
  kind: "item" | "step";
  /** The key of its row in the lists. */
  key: string;
};

export type Opened = OpenedRow & {
  /** Whether the history has an entry for it. */
  hasEntry: boolean;
};

export const opened = signal<Opened | null>(null);
