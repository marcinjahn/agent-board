/* What the rows of the Decisions view show that changes between redraws: of all rows as the stores
   have it, and of one row as it is handed to it. */

import type { ReadReport } from "../rules/read-reports.ts";
import * as RowStore from "../stores/rows.ts";
import type { Unsaved } from "../stores/rows.ts";
import * as TapStore from "../stores/tap.ts";

export type RowValues = {
  copied: { row: string; key: string } | null;
  folded: Record<string, true>;
  wholeReports: Record<string, true>;
  readReports: Record<string, ReadReport>;
  drafts: Record<string, string>;
  unsaved: Record<string, Unsaved>;
  /** The key of the row a tapped notification was about. */
  pointedAt: string | null;
};

/* What one row shows of them. */
export type OwnValues = {
  /** The key of the copy control used last. */
  copied: string | null;
  folded: boolean;
  wholeReport: boolean;
  readReport: ReadReport | undefined;
  draft: string | undefined;
  unsaved: Unsaved | undefined;
  pointedAt: boolean;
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

/* `key` is that of the row. */
export function ownValues(values: RowValues, key: string): OwnValues {
  const { copied } = values;
  return {
    copied: copied?.row === key ? copied.key : null,
    folded: !!values.folded[key],
    wholeReport: !!values.wholeReports[key],
    readReport: values.readReports[key],
    draft: values.drafts[key],
    unsaved: values.unsaved[key],
    pointedAt: values.pointedAt === key,
  };
}
