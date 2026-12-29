/* What the server has told of the work on the step whose sheet is open. */

import { signal } from "@preact/signals";

import type {
  ChangedFileAnswer,
  ChangesUnavailable,
  TaskChanges,
  TaskTimeline,
  TimelineLine,
} from "../payloads.ts";
import type { TimelinePage } from "../rules/task-timeline.ts";

/* `failed`: it was asked for and has not come yet. `none`: the server has none for the step. */
export type Told<Answer> =
  { state: "awaited" | "failed" | "none" } | { state: "told"; answer: Answer };

/* The files that a task has changed, which are asked for only when the user unfolds them. */
export type StepChanges = {
  isUnfolded: boolean;
  /** `failed`: no answer came. `none`: the server has none for the step. */
  request: "notAsked" | "asked" | "answered" | "failed" | "none";
  /** The newest list that came. It stays while a later reading brings none that may yet come. */
  list: TaskChanges | null;
  /** Why the last answer had no list. */
  unavailable: ChangesUnavailable | null;
  /** The lines of the timeline that were known when `list` was asked for; null if none were. */
  knownLines: TimelineLine[] | null;
  /** The paths of the files whose diffs are unfolded. */
  unfoldedFiles: ReadonlySet<string>;
  /** By path, the files that were asked for by themselves. */
  files: ReadonlyMap<string, Told<ChangedFileAnswer>>;
};

export const NO_CHANGES: StepChanges = {
  isUnfolded: false,
  request: "notAsked",
  list: null,
  unavailable: null,
  knownLines: null,
  unfoldedFiles: new Set(),
  files: new Map(),
};

export type StepWork = {
  timeline: Told<TaskTimeline>;
  /** The lines before those of `timeline` that the user asked for, the nearest page first. */
  earlierPages: TimelinePage[];
  /** What became of the user's last wish for a further page. */
  earlierWish: "none" | "asked" | "failed";
  changes: StepChanges;
};

/* Null while no sheet is open whose work is asked for. */
export const work = signal<StepWork | null>(null);
