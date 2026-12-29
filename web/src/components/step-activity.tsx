/* The block "Activity" of a task's sheet: what its agents do and did. It follows its store by
   itself, so that an answer draws nothing else of the page. */

import type { ComponentChildren } from "preact";

import { stepMark } from "../rules/row-marks.ts";
import { waitsForUser } from "../rules/step-sentences.ts";
import { activityOf, NOT_TOLD } from "../rules/task-activity.ts";
import type { Activity, ActivityFact } from "../rules/task-activity.ts";
import { withEarlier } from "../rules/task-timeline.ts";
import { markKind } from "../rules/initiative-section.ts";
import * as StepWorkStore from "../stores/step-work.ts";
import { Mark } from "./marks.tsx";
import { Since } from "./row-parts.tsx";

type Props = {
  inProgress: boolean;
  /** Another number when the block is to say anew how long ago something was. */
  timeLabels: number;
};

export function StepActivity({ inProgress }: Props) {
  const activity = shownActivity(inProgress);
  if (!activity) return null;
  return (
    <section class="step-work">
      <h3>Activity</h3>
      {"sentence" in activity ? (
        <p>{activity.sentence}</p>
      ) : (
        <dl class="step-facts">
          {activity.facts.map((fact) => (
            <div key={fact.name} class="step-fact">
              <dt>{fact.name}</dt>
              <dd
                class={
                  fact.kind === "text" && fact.forUser ? "waits" : undefined
                }
              >
                {saidOf(fact)}
              </dd>
            </div>
          ))}
        </dl>
      )}
    </section>
  );
}

function shownActivity(inProgress: boolean): Activity | null {
  const work = StepWorkStore.work.value;
  if (work?.timeline.state === "failed") return { sentence: NOT_TOLD };
  return work?.timeline.state === "told"
    ? activityOf(
        withEarlier(work.timeline.answer, work.earlierPages),
        inProgress,
      )
    : null;
}

function saidOf(fact: ActivityFact): ComponentChildren {
  switch (fact.kind) {
    case "says":
      return (
        <span class="step-now">
          <Mark mark={stepMark(markKind(fact.says), waitsForUser(fact.says))} />
          <span>{fact.says.text}</span>
        </span>
      );
    case "time":
      return <Since iso={fact.at} />;
    case "text":
      return fact.text;
  }
}
