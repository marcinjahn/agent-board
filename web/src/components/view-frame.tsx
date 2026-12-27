/* The frame that every custom view and the items stand in. */

import type { ComponentChildren } from "preact";
import { useRef } from "preact/hooks";

import { headRowKey } from "../decisions-lists.ts";
import type { FrameHead } from "../decisions-lists.ts";
import type { ShownNote } from "../views.ts";
import { Count, Icon, SignBeside } from "./marks.tsx";
import { Since } from "./row-parts.tsx";
import { useTrackedRow } from "./tracked-row.ts";

type FrameProps = {
  frameKey: string;
  head: FrameHead;
  onFold: (open: boolean) => void;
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
        <div class="view-bar">
          <h2>
            <button
              class="view-fold"
              type="button"
              id={frameKey + "/fold"}
              aria-expanded={head.open}
              onClick={() => onFold(!head.open)}
            >
              <span class="view-title">
                {head.kind && (
                  <>
                    <span class="view-kind">{head.kind}</span>{" "}
                  </>
                )}
                <span class="view-name" id={titleId}>
                  {head.title}
                </span>{" "}
                <span class="view-count" hidden={head.count == null && !head.progress}>
                  {needsUser && head.count ? (
                    <Count count={Number(head.count)} />
                  ) : (
                    <CountText {...head} />
                  )}
                </span>
              </span>
              <Icon name="fold" />
            </button>
          </h2>
          {tools}
        </div>
        <div class="view-summary" hidden={!head.notes.length}>
          {head.notes.map((note, index) => (
            <SummaryNote key={index} {...note} />
          ))}
        </div>
      </div>
      {empty && (
        <p class="empty view-empty" hidden={!head.open}>
          {empty}
        </p>
      )}
      {children}
    </section>
  );
}

/* The meter is for the eye alone: the count says it in words. */
function CountText({ count, progress }: Pick<FrameHead, "count" | "progress">) {
  if (!progress) return <>{count}</>;
  const share = Math.min(1, progress.done / progress.total);
  return (
    <>
      <span class="count-text">{count}</span>
      <span class="meter" aria-hidden="true" style={{ "--share": share.toFixed(2) }} />
    </>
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
