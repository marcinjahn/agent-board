/* The diff of one file. It may have thousands of lines, so each is one element, and none is drawn
   again while the text is the same. */

import { diffLines, gutters } from "../rules/unified-diff.ts";
import { DrawnOnChange } from "./drawn-on-change.ts";

type FileDiffProps = { path: string; text: string };

export class FileDiff extends DrawnOnChange<FileDiffProps> {
  override render({ path, text }: FileDiffProps) {
    const lines = diffLines(text);
    if (!lines.length) return <p class="changed-note">No lines changed.</p>;
    const before = gutters(lines);
    return (
      <div
        class="diff"
        role="region"
        aria-label={"Diff of " + path}
        tabIndex={0}
        data-scrolls=""
      >
        <div class="diff-lines">
          {/* The style sheet draws the gutter, so that no selection takes it. An empty line needs its
              break to be in what is copied. */}
          {lines.map((line, index) => (
            <div
              key={index}
              class={"diff-line " + line.kind}
              data-gutter={before[index]}
            >
              {line.text || "\n"}
            </div>
          ))}
        </div>
      </div>
    );
  }
}
