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
  /** The time of `since` or `at` is a phrase of its own behind the text: the part takes lines of its
      own, so that the time is read as that of the text alone, and no limit of lines cuts it. */
  timeApart?: boolean;
  /** What is heard in place of `text`, where the drawn one leaves out what the eye does not need. */
  spoken?: string;
  tone?: "warn";
  /** `whole` never breaks. `limited` takes three lines at most and ends in dots where it has more;
      `capped` takes two, and shows nothing of a third. Any other part takes the lines that it
      needs. */
  look?: "whole" | "limited" | "capped";
};

/* Empty where the part has no time, or one that cannot be read. */
function partTime({ since, at, clockAt }: LinePart): string {
  if (since) return lasting(since);
  if (at) return ago(at);
  return clockAt ? clockOrDay(clockAt, Date.now()) : "";
}

/* The text of a part and, where the time stands apart from it, the time: one phrase or two. A time
   that is empty or cannot be read is left out, and the text stays. */
export function partPhrases(part: LinePart): string[] {
  const words = [part.text, partTime(part)].filter(Boolean);
  return part.timeApart ? words : [words.join(" ")];
}

export function partWords(part: LinePart): string {
  return partPhrases(part).join(", ");
}

/* The words of a part in two pieces: `held` is its time with the word before it, which stay on one
   line, and `before` is what stands before them. */
export function partPieces(part: LinePart): { before: string; held: string } {
  if (!partTime(part)) return { before: part.text, held: "" };
  const start = part.text.lastIndexOf(" ") + 1;
  return {
    before: part.text.slice(0, start),
    held: partWords(part).slice(start),
  };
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
