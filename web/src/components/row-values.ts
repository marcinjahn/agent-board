/* What the rows of the Decisions view show that changes between redraws. */

import { createContext } from "preact";
import { useContext } from "preact/hooks";

import * as RowStore from "../stores/rows.ts";
import type { Unsaved } from "../stores/rows.ts";

export type RowValues = {
  copied: { sid: string; key: string } | null;
  folded: Record<string, true>;
  drafts: Record<string, string>;
  unsaved: Record<string, Unsaved>;
};

export function readRowValues(): RowValues {
  return {
    copied: RowStore.copied.value,
    folded: RowStore.folded.value,
    drafts: RowStore.drafts.value,
    unsaved: RowStore.unsaved.value,
  };
}

const Values = createContext<RowValues>({ copied: null, folded: {}, drafts: {}, unsaved: {} });

export const RowValuesProvider = Values.Provider;

export function useRowValues(): RowValues {
  return useContext(Values);
}
