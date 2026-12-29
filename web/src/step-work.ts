/* Asks what was done for the task whose sheet is open, for as long as it is open. */

import type { ListsSnapshot } from "./overview-lists.ts";
import { isTimeline } from "./rules/task-activity.ts";
import { withEarlier } from "./rules/task-timeline.ts";
import type { TimelinePage } from "./rules/task-timeline.ts";
import { getForReply, sessionPath } from "./server.ts";
import type { Reply } from "./server.ts";
import { closeChanges, followTimeline, openChanges } from "./step-changes.ts";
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
    StepWorkStore.work.value = {
      timeline: { state: "awaited" },
      earlierPages: [],
      earlierWish: "none",
      changes: StepWorkStore.NO_CHANGES,
    };
    openChanges(path);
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
  closeChanges();
  StepWorkStore.work.value = null;
}

function nextRound(): void {
  if (!followed) return;
  if (followed.inProgress || followed.hasFailed) followed.isDue = true;
  askIfDue();
}

/* Asks for the lines before the oldest ones that are held, after a request that is on its way. */
export function askEarlier(): void {
  const work = StepWorkStore.work.value;
  if (!work || work.earlierWish === "asked") return;
  StepWorkStore.work.value = { ...work, earlierWish: "asked" };
  askIfDue();
}

function askIfDue(): void {
  if (!followed || followed.request || document.hidden) return;
  if (followed.isDue) void askNewest(followed);
  else if (StepWorkStore.work.value?.earlierWish === "asked")
    void askPageBefore(followed);
}

async function askNewest(asked: Followed): Promise<void> {
  const { signal } = (asked.request = new AbortController());
  asked.isDue = false;
  clearTimeout(asked.round);
  asked.round = setTimeout(nextRound, EVERY_MS);
  const timeline = await timelineAt(asked.path, null, signal);
  if (signal.aborted) return;
  const pages = timeline && (await pagesUnder(timeline, asked.path, signal));
  if (signal.aborted) return;
  asked.request = null;
  asked.hasFailed = !pages;
  if (timeline && pages) take(timeline, pages);
  else take({ state: "failed" }, []);
  askIfDue();
}

async function askPageBefore(asked: Followed): Promise<void> {
  const { signal } = (asked.request = new AbortController());
  const pages = await pagesFrom(oldestCursor(), 1, asked.path, signal);
  if (signal.aborted) return;
  asked.request = null;
  const work = StepWorkStore.work.value;
  if (work)
    StepWorkStore.work.value = pages
      ? {
          ...work,
          earlierPages: [...work.earlierPages, ...pages],
          earlierWish: "none",
        }
      : { ...work, earlierWish: "failed" };
  askIfDue();
}

function oldestCursor(): string | null {
  const work = StepWorkStore.work.value;
  return work?.timeline.state === "told"
    ? withEarlier(work.timeline.answer, work.earlierPages).earlier
    : null;
}

/* As many pages as are held that end where the lines of `timeline` begin; null when one of them did
   not come. The held ones do while that place has not moved. */
async function pagesUnder(
  timeline: StepWork["timeline"],
  path: string,
  signal: AbortSignal,
): Promise<TimelinePage[] | null> {
  const work = StepWorkStore.work.value;
  if (timeline.state !== "told" || work?.timeline.state !== "told") return [];
  const { earlier } = timeline.answer;
  return earlier === work.timeline.answer.earlier
    ? work.earlierPages
    : pagesFrom(earlier, work.earlierPages.length, path, signal);
}

async function pagesFrom(
  cursor: string | null,
  count: number,
  path: string,
  signal: AbortSignal,
): Promise<TimelinePage[] | null> {
  const pages: TimelinePage[] = [];
  let before = cursor;
  while (before !== null && pages.length < count) {
    const page: StepWork["timeline"] | null = await timelineAt(
      path,
      before,
      signal,
    );
    if (signal.aborted || page?.state !== "told") return null;
    const { lines, earlier } = page.answer;
    pages.push({ lines, earlier });
    before = earlier;
  }
  return pages;
}

function timelineAt(
  path: string,
  before: string | null,
  signal: AbortSignal,
): Promise<StepWork["timeline"] | null> {
  const query = before === null ? "" : "?before=" + encodeURIComponent(before);
  return getForReply(path + "/timeline" + query, signal).then(
    timelineIn,
    () => null,
  );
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
function take(
  timeline: StepWork["timeline"],
  earlierPages: TimelinePage[],
): void {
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
  StepWorkStore.work.value = { ...work, timeline, earlierPages };
  followTimeline();
}
