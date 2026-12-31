/* What the rows of the Overview show that changes between redraws: of all rows as the stores
   have it, and of one row as it is handed to it. */

import type { ReadReport } from "../rules/read-reports.ts";
import * as RowStore from "../stores/rows.ts";
import type { Unsaved } from "../stores/rows.ts";
import * as TapStore from "../stores/tap.ts";

export type RowValues = {
  copied: { row: string; key: string } | null;
  readReports: Record<string, ReadReport>;
  drafts: Record<string, string>;
  unsaved: Record<string, Unsaved>;
  /** The row a tapped notification was about. */
  pointedAt: TapStore.PointedRow | null;
};

export type Pointed = "marked" | "fading";

export function pointedOf(
  pointed: TapStore.PointedRow | null,
  key: string,
): Pointed | undefined {
  if (pointed?.key !== key) return undefined;
  return pointed.fading ? "fading" : "marked";
}

export function pointedAttributes(pointed: Pointed | undefined) {
  return {
    "data-landed": pointed === "marked" ? "" : undefined,
    "data-fading": pointed === "fading" ? "" : undefined,
  };
}

/* What one row shows of them. */
export type OwnValues = {
  /** The key of the copy control used last. */
  copied: string | null;
  readReport: ReadReport | undefined;
  draft: string | undefined;
  unsaved: Unsaved | undefined;
  pointedAt: Pointed | undefined;
};

export function readRowValues(): RowValues {
  return {
    copied: RowStore.copied.value,
    readReports: RowStore.readReports.value,
    drafts: RowStore.drafts.value,
    unsaved: RowStore.unsaved.value,
    pointedAt: TapStore.pointedAt.value,
  };
}

/* `key` is that of the row. */
export function ownValues(values: RowValues, key: string): OwnValues {
  const { copied } = values;
  return {
    copied: copied?.row === key ? copied.key : null,
    readReport: values.readReports[key],
    draft: values.drafts[key],
    unsaved: values.unsaved[key],
    pointedAt: pointedOf(values.pointedAt, key),
  };
}
