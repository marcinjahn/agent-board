/* What the server has told of the work on the step whose sheet is open. */

import { signal } from "@preact/signals";

import type { TaskTimeline } from "../payloads.ts";
import type { TimelinePage } from "../rules/task-timeline.ts";

/* `failed`: it was asked for and has not come yet. `none`: the server has none for the step. */
export type Told<Answer> =
  { state: "awaited" | "failed" | "none" } | { state: "told"; answer: Answer };

export type StepWork = {
  timeline: Told<TaskTimeline>;
  /** The lines before those of `timeline` that the user asked for, the nearest page first. */
  earlierPages: TimelinePage[];
  /** What became of the user's last wish for a further page. */
  earlierWish: "none" | "asked" | "failed";
};

/* Null while no sheet is open whose work is asked for. */
export const work = signal<StepWork | null>(null);
