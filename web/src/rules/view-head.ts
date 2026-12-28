/* What stands where in the head of a custom view. */

import type { Progress } from "../views.ts";

export type HeadFacts = {
  title: string;
  /** What kind of thing the title names. */
  kind: string | null;
  count: number | string | null;
  progress: Progress | null;
};

export type HeadParts = {
  title: string;
  /** The single number beside the title. */
  number: number | null;
  /** The line under the title, null where there is nothing for it. */
  summary: Summary | null;
};

export type Summary = {
  name: string | null;
  text: string | null;
  /** From 0 to 1. */
  share: number | null;
};

/* A kind is the title, and what it is the kind of is named in the summary. A count in words belongs
   to the summary as well: no number is read out of it. */
export function headParts({
  title,
  kind,
  count,
  progress,
}: HeadFacts): HeadParts {
  const summary: Summary = {
    name: kind ? title : null,
    text: typeof count === "string" && count ? count : null,
    share: progress && Math.min(1, progress.done / progress.total),
  };
  return {
    title: kind || title,
    number: typeof count === "number" ? count : null,
    summary: Object.values(summary).every((part) => part === null)
      ? null
      : summary,
  };
}
