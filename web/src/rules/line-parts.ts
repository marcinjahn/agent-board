/* The rule of how the parts of a line are worded. A part holds its time as data: it is worded where
   it is drawn, so that it is right each time the line is drawn again. */

import { ago, lasting } from "./time-ago.ts";

export type LinePart = {
  text: string;
  /** Since when what `text` says lasts; its duration follows the text. */
  since?: string;
  /** When what `text` names happened; how long ago that was follows the text. */
  at?: string;
};

/* A time that is empty or cannot be read is left out, and the text stays. */
export function partWords({ text, since, at }: LinePart): string {
  const time = since ? lasting(since) : at ? ago(at) : "";
  return [text, time].filter(Boolean).join(" ");
}

/* All the parts in one text, for where they are not drawn as parts. */
export function lineWords(parts: readonly LinePart[]): string {
  return parts.map(partWords).filter(Boolean).join(", ");
}
