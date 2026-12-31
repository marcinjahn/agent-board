/* A line made of parts, each of which stays whole where the line wraps. */

import type { ComponentChildren } from "preact";

import { boardNow } from "../kept-clock.ts";
import { lineWords, partPieces, partWords } from "../rules/line-parts.ts";
import type { LinePart } from "../rules/line-parts.ts";

type DrawnPart = LinePart & {
  /** What is seen in place of the words, where they are not of one colour. */
  drawn?: ComponentChildren;
};

function PartWords({ part, now }: { part: LinePart; now: number }) {
  const { before, held } = partPieces(part, now);
  return (
    <>
      {before}
      {held && <span class="line-part-held">{held}</span>}
    </>
  );
}

/* The parts as one text, which ends in dots where it is longer than its line. */
export function CutParts({ parts }: { parts: readonly LinePart[] }) {
  const now = boardNow();
  const words = parts
    .map((part) => partWords(part, now))
    .filter(Boolean)
    .join(" · ");
  return (
    <span class="cut-parts" title={words}>
      {words}
    </span>
  );
}

/* The separators are drawn by the style sheet and a part may have no room, so a screen reader gets
   all the parts in one text of its own. */
export function LineParts({ parts }: { parts: readonly DrawnPart[] }) {
  const now = boardNow();
  return (
    <span class="parts-line">
      <span class="visually-hidden">{lineWords(parts, now)}</span>
      <span class="line-parts" aria-hidden="true">
        {parts.map((part, index) => {
          const words = <PartWords part={part} now={now} />;
          return partWords(part, now) ? (
            <span
              key={index}
              class={
                "line-part" +
                (part.tone ? " " + part.tone : "") +
                (part.look === "whole" ? " whole" : "") +
                (part.alone ? " alone" : "")
              }
              data-ts={part.since || part.at || undefined}
            >
              {/* A box of its own, because the limit cuts what stands outside it, as the separator
                  does. */}
              {part.look === "limited" || part.look === "capped" ? (
                <span class={"line-part-" + part.look}>{words}</span>
              ) : (
                (part.drawn ?? words)
              )}
            </span>
          ) : null;
        })}
      </span>
    </span>
  );
}
