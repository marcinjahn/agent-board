/* The outline of what a column shows, from top to bottom: parts that hold rows or further parts. It
   says what an update did to the rows, wherever they stand. */

import * as ListUpdate from "./list-update.ts";
import type { Row, Step } from "./list-update.ts";

export type Outline = Row & {
  /** Can be what keeps the page in place. */
  isRow?: boolean;
  /** In a closed part, so neither it nor what is below it is on the page to be seen. */
  folded?: boolean;
  children?: Outline[];
};

/* The rows below `parts` that are on the page to be seen, from top to bottom. */
export function openRowsOf(parts: Outline[]): Row[] {
  return parts
    .filter((part) => !part.folded)
    .flatMap((part) =>
      part.children ? openRowsOf(part.children) : part.isRow ? [part] : [],
    );
}

/* All rows below `parts`, from top to bottom. */
export function rowsOf(parts: Outline[]): Row[] {
  return parts.flatMap((part) =>
    part.children ? rowsOf(part.children) : part.isRow ? [part] : [],
  );
}

/* The steps that turn `before` into `wanted`, with one for every row that goes with its part. */
export function stepsBetween(before: Outline[], wanted: Outline[]): Step[] {
  const wantedKeys = new Set(wanted.map((part) => part.key));
  const gone = before.filter(
    (part) => part.children && !wantedKeys.has(part.key),
  );
  return [
    ...ListUpdate.steps(before, wanted),
    ...ListUpdate.steps(rowsOf(gone), []),
    ...wanted.flatMap((part) =>
      part.children
        ? stepsBetween(
            before.find(({ key }) => key === part.key)?.children ?? [],
            part.children,
          )
        : [],
    ),
  ];
}
