/* What the server has told of the work on the step whose sheet is open. */

import { signal } from "@preact/signals";

import type {
  ChangedFileAnswer,
  ChangesUnavailable,
  PhaseAgents,
  PhaseChanges,
  TaskChanges,
  TaskTimeline,
  TimelineLine,
} from "../payloads.ts";
import type { TimelinePage } from "../rules/task-timeline.ts";

/* `failed`: it was asked for and has not come yet. `none`: the server has none for the step. */
export type Told<Answer> =
  { state: "awaited" | "failed" | "none" } | { state: "told"; answer: Answer };

/* The files that a task or a phase has changed, which are asked for only when the user unfolds
   them. */
export type StepChanges = {
  isUnfolded: boolean;
  /** `failed`: no answer came. `none`: the server has none for the step. */
  request: "notAsked" | "asked" | "answered" | "failed" | "none";
  /** Whether the reading that is asked for is the first one. */
  isFirst: boolean;
  /** The newest list that came. It stays while a later reading brings none that may yet come. */
  list: TaskChanges | PhaseChanges | null;
  /** Why the last answer had no list. */
  unavailable: ChangesUnavailable | null;
  /** The lines of the timeline that were known when the shown list, or the lasting reason for
      none, was asked for; null if none were. */
  knownLines: TimelineLine[] | null;
  /** Whether the step was in progress when the shown list, or the lasting reason for none, was
      asked for. */
  wasInProgress: boolean;
  /** Whether a phase's files are shown under the commit of each task. */
  isByTask: boolean;
  /** The files whose diffs are unfolded, by `fileKey()`. */
  unfoldedFiles: ReadonlySet<string>;
  /** By `fileKey()`, the files that were asked for by themselves. */
  files: ReadonlyMap<string, Told<ChangedFileAnswer>>;
};

export const NO_CHANGES: StepChanges = {
  isUnfolded: false,
  request: "notAsked",
  isFirst: true,
  list: null,
  unavailable: null,
  knownLines: null,
  wasInProgress: false,
  isByTask: false,
  unfoldedFiles: new Set(),
  files: new Map(),
};

export type StepWork = {
  /** `none` for a phase, which has no timeline. */
  timeline: Told<TaskTimeline>;
  /** The lines before those of `timeline` that the user asked for, the nearest page first. */
  earlierPages: TimelinePage[];
  /** What became of the user's last wish for a further page. */
  earlierWish: "none" | "asked" | "failed";
  /** The agents that worked for a phase, once they were told; null for a task. */
  agents: PhaseAgents | null;
  changes: StepChanges;
};

/* Null while no sheet is open whose work is asked for. */
export const work = signal<StepWork | null>(null);

/* When the timeline was last read with success, though it said nothing new. */
export const timelineReadAt = signal<number | null>(null);
