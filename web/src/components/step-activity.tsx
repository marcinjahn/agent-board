/* The block "Activity" of a task's sheet: what its agents do and did. It follows its store by
   itself, so that an answer draws nothing else of the page. */

import type { ComponentChildren } from "preact";

import { stepMark } from "../rules/row-marks.ts";
import { waitsForUser } from "../rules/step-sentences.ts";
import { activityOf, NOT_TOLD } from "../rules/task-activity.ts";
import type { Activity, ActivityFact } from "../rules/task-activity.ts";
import { markKind } from "../rules/initiative-section.ts";
import * as StepWorkStore from "../stores/step-work.ts";
import { Mark } from "./marks.tsx";
import { Since } from "./row-parts.tsx";

export function StepActivity({ inProgress }: { inProgress: boolean }) {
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
  const timeline = StepWorkStore.work.value?.timeline;
  if (timeline?.state === "failed") return { sentence: NOT_TOLD };
  return timeline?.state === "told"
    ? activityOf(timeline.answer, inProgress)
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
