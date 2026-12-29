/* How many files the agents of a task have edited, counted from the lines of its timeline. */

import type { TaskTimeline, TimelineLine } from "../payloads.ts";

/* With one of these reasons for more agents than are counted, every known agent still has all its
   edits in the lines. */
const LINES_ARE_WHOLE = ["openLaunch", "startNotSeen"];

const EDITED_NOTHING = ["running", "failed", "denied", "refused"];

/* Null where the lines may not tell of every edit, or do not say whether a file was edited. What a
   command has changed is not counted. */
export function editedFiles(timeline: TaskTimeline): number | null {
  const { lines } = timeline;
  if (!hasEveryLine(timeline)) return null;
  const isSure = new Map<string, boolean>();
  for (const line of lines) {
    if (line.kind !== "edit" || editedNoFileOfTask(line)) continue;
    if (!line.file) return null;
    isSure.set(line.file, isSure.get(line.file) || line.marks.length === 0);
  }
  return [...isSure.values()].every(Boolean) ? isSure.size : null;
}

function hasEveryLine(timeline: TaskTimeline): boolean {
  return (
    timeline.setting === "full" &&
    timeline.reports &&
    timeline.tied &&
    timeline.callsNotKept === 0 &&
    timeline.earlier === null &&
    timeline.agents.atLeast.every((why) => LINES_ARE_WHOLE.includes(why)) &&
    !timeline.lines.some((line) => line.kind === "unreadable")
  );
}

/* The marks of a line that stands for several edits are those of the last one: the ones before it
   may have been done. */
export function editedNoFileOfTask({
  marks,
  count = 1,
}: TimelineLine): boolean {
  return (
    marks.includes("outsideWorkspace") ||
    (count === 1 && marks.some((mark) => EDITED_NOTHING.includes(mark)))
  );
}
