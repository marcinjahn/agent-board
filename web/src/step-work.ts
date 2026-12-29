/* Asks what was done for the task whose sheet is open, for as long as it is open. */

import type { ListsSnapshot } from "./overview-lists.ts";
import { isTimeline } from "./rules/task-activity.ts";
import { getForReply, sessionPath } from "./server.ts";
import type { Reply } from "./server.ts";
import * as StepWorkStore from "./stores/step-work.ts";
import type { StepWork } from "./stores/step-work.ts";

const EVERY_MS = 10000;

type Followed = {
  path: string;
  inProgress: boolean;
  isDue: boolean;
  /** Its request that is on its way. */
  request: AbortController | null;
  /** Whether the last request brought no answer. */
  hasFailed: boolean;
  round?: ReturnType<typeof setTimeout>;
};

let followed: Followed | null = null;

/* A page in sight again asks at once. */
export function followSight(): void {
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden && !followed?.request) nextRound();
  });
}

/* To be called with the lists on screen whenever they or the row that is open by itself change, and
   with null when none is open any more. */
export function followOpenedStep(lists: ListsSnapshot | null): void {
  const step = lists?.opened?.kind === "step" ? lists.opened.step : null;
  if (!lists || !step || step.address.task === null) {
    leave();
    return;
  }
  const { phase, task } = step.address;
  const path =
    sessionPath(lists.sid) +
    "/initiative/phases/" +
    encodeURIComponent(phase) +
    "/tasks/" +
    encodeURIComponent(task);
  if (followed?.path !== path) {
    leave();
    followed = {
      path,
      inProgress: step.inProgress,
      isDue: true,
      request: null,
      hasFailed: false,
    };
    StepWorkStore.work.value = { timeline: { state: "awaited" } };
  } else if (followed.inProgress !== step.inProgress) {
    followed.inProgress = step.inProgress;
    followed.isDue = true;
  }
  askIfDue();
}

function leave(): void {
  if (!followed) return;
  clearTimeout(followed.round);
  followed.request?.abort();
  followed = null;
  StepWorkStore.work.value = null;
}

function nextRound(): void {
  if (!followed) return;
  if (followed.inProgress || followed.hasFailed) followed.isDue = true;
  askIfDue();
}

function askIfDue(): void {
  if (!followed?.isDue || followed.request || document.hidden) return;
  const asked = followed;
  const request = new AbortController();
  asked.isDue = false;
  asked.request = request;
  clearTimeout(asked.round);
  asked.round = setTimeout(nextRound, EVERY_MS);
  getForReply(asked.path + "/timeline", request.signal)
    .then(timelineIn, () => null)
    .then((timeline) => {
      if (followed !== asked) return;
      asked.request = null;
      asked.hasFailed = !timeline;
      take(timeline ?? { state: "failed" });
      askIfDue();
    });
}

/* Null for a reply that does not say what was done. A server that does not know the task, or the
   whole question, replies 404. */
function timelineIn(reply: Reply): StepWork["timeline"] | null {
  if (reply.status === 404) return { state: "none" };
  return reply.ok && isTimeline(reply.body)
    ? { state: "told", answer: reply.body }
    : null;
}

/* A failure takes nothing away that was told before. */
function take(timeline: StepWork["timeline"]): void {
  const work = StepWorkStore.work.value;
  if (!work) return;
  const held = work.timeline;
  if (held.state === "told") {
    if (timeline.state === "failed") return;
    if (
      timeline.state === "told" &&
      timeline.answer.stamp === held.answer.stamp
    )
      return;
  } else if (held.state === timeline.state) return;
  StepWorkStore.work.value = { ...work, timeline };
}
