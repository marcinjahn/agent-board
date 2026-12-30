/* The steps of a deployment in one line, for its row. */

import type { Step, StepsLine } from "../rules/deploys.ts";
import { Mark } from "./marks.tsx";

/* A phone has the names of the others hidden by its styles. The line is drawn for the eye alone: a
   screen reader gets the sentence. */
export function DeploySteps({
  line: { before, current, after, more, sentence },
}: {
  line: StepsLine;
}) {
  return (
    <span class="deploy-steps">
      <span class="visually-hidden">{sentence}</span>
      <span class="deploy-steps-line" aria-hidden="true">
        {before.length > 0 && (
          <span class="deploy-steps-before">
            {before.map((step, index) => (
              <OneStep key={index} step={step} arrow="after" />
            ))}
          </span>
        )}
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
      <span class="deploy-step-name">{name}</span>
      {time && <span>{time}</span>}
      {note && <span class="deploy-step-name">{note}</span>}
      {arrow === "after" && <span>›</span>}
    </span>
  );
}
