/* The words that only the sheet of a phase has: how many agents worked for it, where its changes
   end, and the heading over the files of one of its commits. */

import type { PhaseAgents, PhaseChanges } from "../payloads.ts";
import { agentsSaid, counted } from "./task-activity.ts";

export function isPhaseAgents(reply: unknown): reply is PhaseAgents {
  const sent = reply as Partial<PhaseAgents> | null;
  return (
    typeof sent?.stamp === "string" &&
    Array.isArray(sent.atLeast) &&
    [sent.coordinatingAgents, sent.agentsOfTasks, sent.helpers, sent.sum].every(
      (count) => typeof count === "number",
    )
  );
}

/* Empty where no agent is known. */
export function phaseAgentsText(agents: PhaseAgents): string {
  const { coordinatingAgents, agentsOfTasks, helpers } = agents;
  return agentsSaid(
    [
      counted(coordinatingAgents, "coordinating agent"),
      agentsOfTasks
        ? agentsOfTasks +
          (agentsOfTasks === 1 ? " agent" : " agents") +
          " of its tasks"
        : "",
      counted(helpers, "helper"),
    ],
    agents,
  );
}

/* A commit's subject that begins with its task, "Task 7: Documents". */
const TASK_SUBJECT = /^Task ([^:\s]+): /;

/* How far the changes of a running phase go; empty for one that is not running. */
export function endsAtText(
  { endsAt }: PhaseChanges,
  inProgress: boolean,
): string {
  return inProgress && endsAt
    ? "up to " + endsAt.replace(TASK_SUBJECT, "Task $1 · ")
    : "";
}

/* A commit that belongs to no known task has its subject alone. */
export function commitHeading({
  task,
  subject,
}: Pick<PhaseChanges["tasks"][number], "task" | "subject">): string {
  if (task === undefined) return subject;
  const named = TASK_SUBJECT.exec(subject);
  const title = named?.[1] === task ? subject.slice(named[0].length) : subject;
  return "Task " + task + " · " + title;
}
