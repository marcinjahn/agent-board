/* The frame that every custom view and the items stand in. */

import type { ComponentChildren } from "preact";
import { useRef } from "preact/hooks";

import { headRowKey } from "../overview-lists.ts";
import type { FrameHead } from "../overview-lists.ts";
import type { ShownNote } from "../views.ts";
import { SignBeside } from "./marks.tsx";
import { Since } from "./row-parts.tsx";
import { SectionHeader } from "./section-header.tsx";
import { useTrackedRow } from "./tracked-row.ts";

type FrameProps = {
  frameKey: string;
  head: FrameHead;
  onFold: (open: boolean, header: Element) => void;
  /** The count is of what needs the user. */
  needsUser?: boolean;
  /** What stands in the head, folded or not. */
  tools?: ComponentChildren;
  /** The sentence where there is nothing to show. */
  empty: string | null;
  /** The name of a custom view. */
  view?: string;
  children: ComponentChildren;
};

export function ViewFrame({
  frameKey,
  head,
  onFold,
  needsUser,
  tools,
  empty,
  view,
  children,
}: FrameProps) {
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
            onClick={(event) => onFold(!head.open, event.currentTarget)}
          >
            <SectionHeader
              head={head}
              titleId={titleId}
              needsUser={needsUser}
            />
          </button>
        </h2>
        {tools}
      </div>
      {head.notes.length > 0 && (
        <div class="view-notes">
          {head.notes.map((note, index) => (
            <HeadNote key={index} {...note} />
          ))}
        </div>
      )}
      <div class="view-body" hidden={!head.open}>
        {empty && <p class="empty view-empty">{empty}</p>}
        {children}
      </div>
    </section>
  );
}

function HeadNote({ text, tone, since }: ShownNote) {
  return (
    <span class={tone ? "hint " + tone : "hint"}>
      {tone && <SignBeside tone={tone} />}
      {text + " "}
      <Since iso={since} />
    </span>
  );
}
