/* The frame that every custom view and the items stand in. */

import type { ComponentChildren } from "preact";
import { useRef } from "preact/hooks";

import { headRowKey } from "../decisions-lists.ts";
import type { FrameHead } from "../decisions-lists.ts";
import type { ShownNote } from "../views.ts";
import { Icon, SignBeside } from "./marks.tsx";
import { Since } from "./row-parts.tsx";
import { useTrackedRow } from "./tracked-row.ts";

type FrameProps = {
  frameKey: string;
  head: FrameHead;
  onFold: (open: boolean) => void;
  /** What stands with the head, folded or not. */
  tools?: ComponentChildren;
  /** The sentence where there is nothing to show. */
  empty: string | null;
  /** The name of a custom view. */
  view?: string;
  children: ComponentChildren;
};

export function ViewFrame({ frameKey, head, onFold, tools, empty, view, children }: FrameProps) {
  const titleId = frameKey + "/title";
  const headRef = useRef<HTMLDivElement>(null);
  useTrackedRow(headRef, headRowKey(frameKey));
  return (
    <section
      class={view === undefined ? "view" : "view custom-view"}
      data-view={view}
      aria-labelledby={titleId}
    >
      <div class="view-head" ref={headRef}>
        <h2>
          <button
            class="view-fold"
            type="button"
            id={frameKey + "/fold"}
            aria-expanded={head.open}
            onClick={() => onFold(!head.open)}
          >
            <span class="view-title">
              <span id={titleId}>{head.title}</span>{" "}
              <span class="view-count" hidden={head.count == null}>
                {head.count}
              </span>
            </span>
            <Icon name="fold" />
          </button>
        </h2>
        <div class="view-summary" hidden={!head.notes.length}>
          {head.notes.map((note, index) => (
            <SummaryNote key={index} {...note} />
          ))}
        </div>
      </div>
      {tools}
      {empty && (
        <p class="empty view-empty" hidden={!head.open}>
          {empty}
        </p>
      )}
      {children}
    </section>
  );
}

function SummaryNote({ text, tone, since }: ShownNote) {
  return (
    <span class={tone ? "hint " + tone : "hint"}>
      {tone && <SignBeside tone={tone} />}
      {text + " "}
      <Since iso={since} />
    </span>
  );
}
