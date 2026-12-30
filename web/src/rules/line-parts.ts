/* The rule of how the parts of a line are worded. A part holds its time as data: it is worded where
   it is drawn, so that it is right each time the line is drawn again. */

import { ago, clockOrDay, lasting } from "./time-ago.ts";
import { sameFields } from "./unchanged.ts";

export type LinePart = {
  text: string;
  /** Since when what `text` says lasts; its duration follows the text. */
  since?: string;
  /** When what `text` names happened; how long ago that was follows the text. */
  at?: string;
  /** When what `text` names happened; the time of day follows the text, or the day alone where that
      was another one. */
  clockAt?: string;
  /** What is heard in place of `text`, where the drawn one leaves out what the eye does not need. */
  spoken?: string;
  tone?: "warn";
  /** `whole` never breaks. `limited` takes three lines at most and ends in dots where it has more;
      `capped` takes two, and shows nothing of a third. Any other part takes the lines that it
      needs. */
  look?: "whole" | "limited" | "capped";
};

/* A time that is empty or cannot be read is left out, and the text stays. */
export function partWords({ text, since, at, clockAt }: LinePart): string {
  const time = since
    ? lasting(since)
    : at
      ? ago(at)
      : clockAt
        ? clockOrDay(clockAt, Date.now())
        : "";
  return [text, time].filter(Boolean).join(" ");
}

/* All the parts in one text, for where they are not drawn as parts. */
export function lineWords(parts: readonly LinePart[]): string {
  return parts
    .map((part) => partWords({ ...part, text: part.spoken ?? part.text }))
    .filter(Boolean)
    .join(", ");
}

export function sameParts(
  before: readonly LinePart[],
  next: readonly LinePart[],
): boolean {
  return (
    before.length === next.length &&
    before.every((part, index) => sameFields(part, next[index]!))
  );
}

export function saysTime(parts: readonly LinePart[]): boolean {
  return parts.some(({ since, at, clockAt }) => !!(since || at || clockAt));
}
