/* The reports that the user has read: the page has them without their body, which it fetches when
   one is opened and keeps until its session writes the report again. */

import { reportVersion } from "./item-rules.ts";

export type ReadReport = {
  /** The writing of the report that this is of. */
  version: string;
  open: boolean;
  /** Null until it is fetched. */
  body: string | null;
  /** The body is asked for. */
  asked: boolean;
};

/* What the page holds of the report as it is written now, or null: a report that was written again
   is closed, and its body no longer the one held. */
export function heldReport(item: unknown, held: ReadReport | undefined): ReadReport | null {
  return held && held.version === reportVersion(item) ? held : null;
}

/* The report `open` or closed; an open one without its body asks for that. */
export function turned(item: unknown, held: ReadReport | undefined, open: boolean): ReadReport {
  const { body, asked } = heldReport(item, held) ?? { body: null, asked: false };
  return { version: reportVersion(item), open, body, asked: asked || (open && body === null) };
}

/* The report once its body came, or null where the request failed. An answer to a request for
   an earlier writing changes nothing. */
export function answered(
  held: ReadReport | undefined,
  version: string,
  body: string | null,
): ReadReport | undefined {
  return held && held.version === version ? { ...held, body, asked: false } : held;
}
