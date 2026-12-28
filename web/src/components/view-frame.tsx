/* What a custom view stands in as one of the groups of the items. */

import type { ComponentChildren } from "preact";
import { useRef } from "preact/hooks";

import { headRowKey } from "../overview-lists.ts";
import type { FrameHead } from "../overview-lists.ts";
import { headerParts } from "../rules/section-header.ts";
import type { ShownNote } from "../views.ts";
import { GroupLabel, PlainRow } from "./grouped-list.tsx";
import { SignBeside } from "./marks.tsx";
import { Since } from "./row-parts.tsx";
import { SummaryLine } from "./section-header.tsx";
import { useTrackedRow } from "./tracked-row.ts";

type FrameProps = {
  frameKey: string;
  /** The name of the view. */
  view: string;
  head: FrameHead;
  onFold: (open: boolean, header: Element) => void;
  /** The sentence where there is nothing to show. */
  empty: string | null;
  children: ComponentChildren;
};

/* `children` are the list of the rows, there only while the group is open. */
export function ViewGroup({
  frameKey,
  view,
  head,
  onFold,
  empty,
  children,
}: FrameProps) {
  const { title, number, summary } = headerParts(head);
  const headRef = useRef<HTMLDivElement>(null);
  useTrackedRow(headRef, headRowKey(frameKey));
  return (
    <div class="grouped custom-view" data-view={view}>
      <div class="grouped-head" ref={headRef}>
        <GroupLabel
          id={titleIdOf(frameKey)}
          label={title}
          number={number ?? undefined}
          fold={
            head.foldable
              ? {
                  id: foldIdOf(frameKey),
                  open: head.open,
                  onToggle: (header) => onFold(!head.open, header),
                }
              : undefined
          }
        />
      </div>
      {(summary || head.notes.length > 0) && (
        <div class="view-line">
          {summary && <SummaryLine {...summary} />}
          <HeadNotes notes={head.notes} />
        </div>
      )}
      {head.open && empty && (
        <ul class="grouped-rows" role="list">
          <PlainRow name={empty} />
        </ul>
      )}
      {head.open && children}
    </div>
  );
}

export function titleIdOf(frameKey: string): string {
  return frameKey + "/title";
}

function foldIdOf(frameKey: string): string {
  return frameKey + "/fold";
}

export function HeadNotes({ notes }: { notes: ShownNote[] }) {
  return (
    <>
      {notes.map(({ text, tone, since }, index) => (
        <span key={index} class={tone ? "hint " + tone : "hint"}>
          {tone && <SignBeside tone={tone} />}
          {text + " "}
          <Since iso={since} />
        </span>
      ))}
    </>
  );
}
