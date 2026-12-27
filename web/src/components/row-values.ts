/* What the rows of the Decisions view show that changes between redraws. */

import { createContext } from "preact";
import { useContext } from "preact/hooks";

import * as RowStore from "../stores/rows.ts";
import type { ReadReport } from "../rules/read-reports.ts";
import type { Unsaved } from "../stores/rows.ts";
import * as TapStore from "../stores/tap.ts";

export type RowValues = {
  copied: { sid: string; key: string } | null;
  folded: Record<string, true>;
  wholeReports: Record<string, true>;
  readReports: Record<string, ReadReport>;
  drafts: Record<string, string>;
  unsaved: Record<string, Unsaved>;
  /** The key of the row a tapped notification was about. */
  pointedAt: string | null;
};

export function readRowValues(): RowValues {
  return {
    copied: RowStore.copied.value,
    folded: RowStore.folded.value,
    wholeReports: RowStore.wholeReports.value,
    readReports: RowStore.readReports.value,
    drafts: RowStore.drafts.value,
    unsaved: RowStore.unsaved.value,
    pointedAt: TapStore.pointedAt.value?.key ?? null,
  };
}

const Values = createContext<RowValues>({
  copied: null,
  folded: {},
  wholeReports: {},
  readReports: {},
  drafts: {},
  unsaved: {},
  pointedAt: null,
});

export const RowValuesProvider = Values.Provider;

export function useRowValues(): RowValues {
  return useContext(Values);
}
