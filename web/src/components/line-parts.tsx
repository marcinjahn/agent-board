/* A line made of parts, each of which stays whole where the line wraps. */

import type { ComponentChildren } from "preact";

import { lineWords, partPieces, partWords } from "../rules/line-parts.ts";
import type { LinePart } from "../rules/line-parts.ts";

type DrawnPart = LinePart & {
  /** What is seen in place of the words, where they are not of one colour. */
  drawn?: ComponentChildren;
};

function PartWords({ part }: { part: LinePart }) {
  const { before, held } = partPieces(part);
  return (
    <>
      {before}
      {held && <span class="line-part-held">{held}</span>}
    </>
  );
}

/* The parts as one text, which ends in dots where it is longer than its line. */
export function CutParts({ parts }: { parts: readonly LinePart[] }) {
  const words = parts.map(partWords).filter(Boolean).join(" · ");
  return (
    <span class="cut-parts" title={words}>
      {words}
    </span>
  );
}

/* The separators are drawn by the style sheet and a part may have no room, so a screen reader gets
   all the parts in one text of its own. */
export function LineParts({ parts }: { parts: readonly DrawnPart[] }) {
  return (
    <span class="parts-line">
      <span class="visually-hidden">{lineWords(parts)}</span>
      <span class="line-parts" aria-hidden="true">
        {parts.map((part, index) => {
          const words = <PartWords part={part} />;
          return partWords(part) ? (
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
