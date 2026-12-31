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
  /** The text says nothing by itself: where there is no time, the part is left out. */
  onlyTimed?: boolean;
  /** The part has lines of its own, which no other part shares. */
  alone?: boolean;
  /** What is heard in place of `text`, where the drawn one leaves out what the eye does not need. */
  spoken?: string;
  tone?: "warn";
  /** `whole` never breaks. `limited` takes three lines at most and ends in dots where it has more;
      `capped` takes two, and shows nothing of a third. Any other part takes the lines that it
      needs. */
  look?: "whole" | "limited" | "capped";
};

/* Empty where the part has no time, or one that cannot be read. `now` is that up to which a
   duration is counted; how long ago something was is told by the device's clock. */
function partTime({ since, at, clockAt }: LinePart, now: number): string {
  if (since) return lasting(since, now);
  if (at) return ago(at);
  return clockAt ? clockOrDay(clockAt, Date.now()) : "";
}

/* A time that is empty or cannot be read is left out, and the text stays, unless it says nothing
   without one. */
export function partWords(part: LinePart, now: number): string {
  const time = partTime(part, now);
  if (part.onlyTimed && !time) return "";
  return [part.text, time].filter(Boolean).join(" ");
}

/* The words of a part in two pieces: `held` is its time with the word before it, which stay on one
   line, and `before` is what stands before them. */
export function partPieces(
  part: LinePart,
  now: number,
): { before: string; held: string } {
  if (!partTime(part, now)) return { before: part.text, held: "" };
  const start = part.text.lastIndexOf(" ") + 1;
  return {
    before: part.text.slice(0, start),
    held: partWords(part, now).slice(start),
  };
}

/* All the parts in one text, for where they are not drawn as parts. */
export function lineWords(parts: readonly LinePart[], now: number): string {
  return parts
    .map((part) => partWords({ ...part, text: part.spoken ?? part.text }, now))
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
