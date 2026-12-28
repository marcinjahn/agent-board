/* What the header of a custom view shows. It stands in the button that folds the view. */

import { headerParts } from "../rules/section-header.ts";
import type { SectionFacts, Summary } from "../rules/section-header.ts";
import { Icon, NumberBox } from "./marks.tsx";

type HeaderProps = {
  head: SectionFacts;
  titleId: string;
};

export function SectionHeader({ head, titleId }: HeaderProps) {
  const { title, number, summary } = headerParts(head);
  return (
    <>
      <span class="view-title">
        <span class="view-name" id={titleId}>
          {title}
        </span>{" "}
        {number !== null && <NumberBox count={number} />}
      </span>
      {summary && (
        <>
          {" "}
          <SummaryLine {...summary} />
        </>
      )}
      <Icon name="fold" />
    </>
  );
}

/* The meter is for the eye alone: the text says it in words. */
export function SummaryLine({ name, text, share }: Summary) {
  return (
    <span class="view-summary">
      {name !== null && (
        <>
          <span class="view-subject" title={name}>
            {name}
          </span>{" "}
        </>
      )}
      {text !== null && <span class="view-progress">{text}</span>}
      {share !== null && (
        <span
          class="meter"
          aria-hidden="true"
          style={{ "--share": share.toFixed(2) }}
        />
      )}
    </span>
  );
}
