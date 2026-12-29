/* What the sheet of a phase or a task of the initiative shows: its state in whole words, then its
   parts one under the other. */

import type { ComponentChildren, RefObject } from "preact";

import type { Fact, StepSheet } from "../rules/initiative-step.ts";
import { stepMark } from "../rules/row-marks.ts";
import { ago } from "../rules/time-ago.ts";
import { Mark } from "./marks.tsx";
import { PhaseAgentsFact } from "./phase-agents.tsx";
import {
  FreeParagraph,
  OutsideLink,
  PullRequestChips,
  Since,
} from "./row-parts.tsx";
import { StepActivity } from "./step-activity.tsx";
import { StepChanges } from "./step-changes.tsx";
import { StepTimeline } from "./step-timeline.tsx";

export function StepHead({ step }: { step: StepSheet }) {
  return (
    <>
      <span class={step.mark.forUser ? "sheet-kind waits" : "sheet-kind"}>
        {step.word}
      </span>
      <span class="sheet-id">{step.id}</span>
    </>
  );
}

/* `timeLabels` is another number when the sheet is to say anew how long ago something was;
   `scroller` is what scrolls the sheet. */
export function StepContent({
  step,
  timeLabels,
  scroller,
}: {
  step: StepSheet;
  timeLabels: number;
  scroller: RefObject<HTMLElement | null>;
}) {
  const { mark, result, facts, description } = step;
  const isPhase = step.address.task === null;
  return (
    <>
      {mark.text && (
        <p class={mark.kind === "warn" ? "step-state warn" : "step-state"}>
          <Mark mark={stepMark(mark.kind, mark.forUser)} />
          <span>{mark.text}</span>
        </p>
      )}
      {!isPhase && <FreeParagraph text={description} />}
      {result && (
        <dl class="step-facts">
          <div class="step-fact long">
            <dt>Result</dt>
            <dd>
              <FreeParagraph text={result} />
            </dd>
          </div>
        </dl>
      )}
      {(facts.length > 0 || isPhase) && (
        <dl class="step-facts">
          {facts.map((fact) => (
            <FactLine key={fact.name} fact={fact} />
          ))}
          {isPhase && <PhaseAgentsFact />}
        </dl>
      )}
      {!isPhase && (
        <>
          <StepActivity inProgress={step.inProgress} timeLabels={timeLabels} />
          <StepTimeline timeLabels={timeLabels} />
        </>
      )}
      {step.showsChanges && (
        <StepChanges
          isPhase={isPhase}
          inProgress={step.inProgress}
          scroller={scroller}
        />
      )}
      {isPhase && <FreeParagraph text={description} />}
    </>
  );
}

function FactLine({ fact }: { fact: Fact }) {
  const said = saidOf(fact);
  if (!said) return null;
  return (
    <div class="step-fact">
      <dt>{fact.name}</dt>
      <dd class={fact.kind === "text" && fact.tone ? fact.tone : undefined}>
        {said}
      </dd>
    </div>
  );
}

function saidOf(fact: Fact): ComponentChildren {
  switch (fact.kind) {
    case "text":
      return fact.text;
    case "time":
      return (
        ago(fact.at) && (
          <>
            <Since iso={fact.at} />
            {fact.after && ", " + fact.after}
          </>
        )
      );
    case "link":
      return <FactLink {...fact} />;
    case "pr":
      return (
        <>
          <FactLink {...fact} />
          {fact.prState !== null && (
            <>
              {" "}
              <PullRequestChips
                prState={fact.prState}
                checks={fact.checks}
                finished={fact.finished}
              />
            </>
          )}
        </>
      );
  }
}

/* The label alone where the plan's address is no web address. The sheet has one link at most, whose
   id keeps the focus on it when the sheet is drawn anew. */
function FactLink({ label, href }: { label: string; href: string | null }) {
  return href === null ? (
    <>{label}</>
  ) : (
    <OutsideLink href={href} label={label} id="step-link" />
  );
}
