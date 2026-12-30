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
export function heldReport(
  item: unknown,
  held: ReadReport | undefined,
): ReadReport | null {
  return held && held.version === reportVersion(item) ? held : null;
}

/* What the sheet of a read report shows: its text, or why it has none. */
export type ShownReport =
  { state: "text"; text: string } | { state: "loading" } | { state: "failed" };

/* `held` is what heldReport() gives, `onScreen` the text that the sheet shows so far, if any: it
   stands until the one asked for has come or failed. */
export function shownReport(
  held: ReadReport | null,
  onScreen: string | null,
): ShownReport {
  if (held && held.body !== null) return { state: "text", text: held.body };
  if (held && !held.asked) return { state: "failed" };
  return onScreen === null
    ? { state: "loading" }
    : { state: "text", text: onScreen };
}

/* The report `open` or closed; an open one without its body asks for that. */
export function turned(
  item: unknown,
  held: ReadReport | undefined,
  open: boolean,
): ReadReport {
  const { body, asked } = heldReport(item, held) ?? {
    body: null,
    asked: false,
  };
  return {
    version: reportVersion(item),
    open,
    body,
    asked: asked || (open && body === null),
  };
}

/* The report once its body came, or null where the request failed. An answer to a request for
   an earlier writing changes nothing. */
export function answered(
  held: ReadReport | undefined,
  version: string,
  body: string | null,
): ReadReport | undefined {
  return held && held.version === version
    ? { ...held, body, asked: false }
    : held;
}
