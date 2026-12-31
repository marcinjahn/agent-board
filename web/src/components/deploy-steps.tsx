/* The steps of a deployment in one line, for its row. */

import type { Step, StepsLine } from "../rules/deploys.ts";
import { Mark } from "./marks.tsx";

/* A phone has the names of the others hidden by its styles. The line is drawn for the eye alone: a
   screen reader gets the sentence.
   The line is filled from its right end, so the steps before the current one come after it here, the
   nearest first: what wraps for want of room is then the earliest. */
export function DeploySteps({
  line: { before, current, after, more, sentence },
}: {
  line: StepsLine;
}) {
  return (
    <span class="deploy-steps">
      <span class="visually-hidden">{sentence}</span>
      <span class="deploy-steps-line" aria-hidden="true">
        <span class="deploy-steps-tail">
          <OneStep step={current} isCurrent />
          {after.length > 0 && (
            <span class="deploy-steps-after">
              {after.map((step, index) => (
                <OneStep key={index} step={step} arrow="before" />
              ))}
            </span>
          )}
          {more && <span class="deploy-steps-more">{more}</span>}
        </span>
        {before
          .map((step, index) => (
            <OneStep key={index} step={step} arrow="after" />
          ))
          .reverse()}
      </span>
    </span>
  );
}

function OneStep({
  step: { name, mark, time, note, isExpected },
  arrow,
  isCurrent,
}: {
  step: Step;
  arrow?: "before" | "after";
  isCurrent?: boolean;
}) {
  return (
    <span
      class={
        "deploy-step" +
        (isCurrent ? " current" : "") +
        (isExpected ? " expected" : "")
      }
    >
      {arrow === "before" && <span>›</span>}
      <Mark mark={mark} />
      <span class="deploy-step-words">
        <span class="deploy-step-name">{name}</span>
        {time && <span class="deploy-step-time">{time}</span>}
        {note && <span class="deploy-step-note">{note}</span>}
      </span>
      {arrow === "after" && <span>›</span>}
    </span>
  );
}
