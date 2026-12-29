/* A line made of parts, each of which stays whole where the line wraps. */

import { lineWords, partWords } from "../rules/line-parts.ts";
import type { LinePart } from "../rules/line-parts.ts";

/* The separators are drawn by the style sheet and a part may have no room, so a screen reader gets
   all the parts in one text of its own. */
export function LineParts({ parts }: { parts: readonly LinePart[] }) {
  return (
    <span class="parts-line">
      <span class="visually-hidden">{lineWords(parts)}</span>
      <span class="line-parts" aria-hidden="true">
        {parts.map((part, index) => {
          const words = partWords(part);
          return words ? (
            <span
              key={index}
              class="line-part"
              data-ts={part.since || part.at || undefined}
            >
              {words}
            </span>
          ) : null;
        })}
      </span>
    </span>
  );
}
