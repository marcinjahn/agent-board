/* What the server has told of the work on the step whose sheet is open. */

import { signal } from "@preact/signals";

import type { TaskTimeline } from "../payloads.ts";

/* `failed`: it was asked for and has not come yet. `none`: the server has none for the step. */
export type Told<Answer> =
  { state: "awaited" | "failed" | "none" } | { state: "told"; answer: Answer };

export type StepWork = {
  timeline: Told<TaskTimeline>;
};

/* Null while no sheet is open whose work is asked for. */
export const work = signal<StepWork | null>(null);
