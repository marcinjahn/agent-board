/* What the header of every main section shows. It stands in what folds the section: the button of a
   view, or the `<summary>` of the history. */

import { headerParts } from "../rules/section-header.ts";
import type { SectionFacts, Summary } from "../rules/section-header.ts";
import { Count, Icon, NumberBox } from "./marks.tsx";

type HeaderProps = {
  head: SectionFacts;
  titleId?: string;
  /** The number is of what needs the user. */
  needsUser?: boolean;
};

export function SectionHeader({ head, titleId, needsUser }: HeaderProps) {
  const { title, number, summary } = headerParts(head);
  return (
    <>
      <span class="view-title">
        <span class="view-name" id={titleId}>
          {title}
        </span>{" "}
        {number !== null &&
          (needsUser && number > 0 ? (
            <Count counted={{ count: number, toRead: 0 }} />
          ) : (
            <NumberBox count={number} />
          ))}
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
function SummaryLine({ name, text, share }: Summary) {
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
        <span class="meter" aria-hidden="true" style={{ "--share": share.toFixed(2) }} />
      )}
    </span>
  );
}
