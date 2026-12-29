/* The words of the block that says what the agents of a task do and did. They come from the
   server's timeline of the task, whose texts are plain text, never markup. */

import type {
  AgentCounts,
  CallCounts,
  TaskTimeline,
  TimelineLine,
  WaitsOn,
} from "../payloads.ts";
import { editedFiles } from "./edited-files.ts";
import type { Says } from "./initiative-section.ts";

export type ActivityFact =
  | { kind: "says"; name: string; says: Says }
  | { kind: "time"; name: string; at: string }
  | { kind: "text"; name: string; text: string; forUser: boolean };

/* Either what there is to say, or one sentence that says why there is nothing. */
export type Activity = { facts: ActivityFact[] } | { sentence: string };

export const NOT_TOLD = "The host could not say what was done.";
const NOT_KNOWN = "No activity is known for this task yet.";
const NOT_REPORTED =
  "This session reports no activity: it was not started with agent-board launch.";

/* Whether the reply has everything that is read here, in `edited-files.ts` and in
   `task-timeline.ts`. */
export function isTimeline(reply: unknown): reply is TaskTimeline {
  const sent = reply as Partial<TaskTimeline> | null;
  return (
    !!sent &&
    typeof sent.stamp === "string" &&
    typeof sent.calls === "object" &&
    sent.calls !== null &&
    Array.isArray(sent.agents?.atLeast) &&
    (sent.earlier === null || typeof sent.earlier === "string") &&
    Array.isArray(sent.lines) &&
    sent.lines.every(isLine)
  );
}

function isLine(line: Partial<TimelineLine> | null): boolean {
  return (
    typeof line?.kind === "string" &&
    typeof line.at === "string" &&
    typeof line.text === "string" &&
    Array.isArray(line.marks)
  );
}

/* Null where there is nothing to say. */
export function activityOf(
  timeline: TaskTimeline,
  inProgress: boolean,
): Activity | null {
  if (!timeline.tied) {
    if (!inProgress) return null;
    return { sentence: timeline.reports ? NOT_KNOWN : NOT_REPORTED };
  }
  const facts = [
    ...(inProgress ? presentFacts(timeline) : []),
    text(inProgress ? "So far" : "Calls", callsText(timeline.calls)),
    text("Files", filesText(editedFiles(timeline), inProgress)),
    text("Agents", agentsText(timeline.agents)),
    text("Launches", timeline.launches > 1 ? String(timeline.launches) : ""),
  ].filter((fact) => fact !== null);
  return facts.length ? { facts } : null;
}

function presentFacts({
  now,
  lastEventAt,
  waitsOn,
}: TaskTimeline): (ActivityFact | null)[] {
  return [
    now && { kind: "says", name: "Now", says: now },
    lastEventAt ? { kind: "time", name: "Last heard", at: lastEventAt } : null,
    waitsOn &&
      text("Waits on", waitText(waitsOn), waitsOn.kind === "permission"),
  ];
}

function text(
  name: string,
  words: string,
  forUser = false,
): ActivityFact | null {
  return words ? { kind: "text", name, text: words, forUser } : null;
}

function waitText({ kind, tool, description }: WaitsOn): string {
  if (kind === "record") return "its session, to record the result";
  if (kind !== "permission") return "";
  const asks = description || tool;
  return "a permission in the terminal" + (asks ? ": " + asks : "");
}

function callsText(calls: CallCounts): string {
  return listed([
    counted(calls.edits, "edit"),
    counted(calls.commands, "command"),
    calls.failedCommands ? calls.failedCommands + " failed" : "",
    counted(calls.readsAndSearches, "read"),
    counted(calls.others, "other call"),
  ]);
}

/* Empty where the number is not known. */
export function filesText(files: number | null, inProgress: boolean): string {
  if (!files) return "";
  return "edited " + counted(files, "file") + (inProgress ? " so far" : "");
}

function agentsText(agents: TaskTimeline["agents"]): string {
  return agentsSaid(
    [
      counted(agents.taskAgents, "task agent"),
      counted(agents.helpers, "helper"),
    ],
    agents,
  );
}

/* The kinds of agents that there are any of, behind their sum where there is more than one kind.
   Empty where there are none. */
export function agentsSaid(
  kinds: string[],
  { sum, atLeast }: Pick<AgentCounts, "sum" | "atLeast">,
): string {
  const present = kinds.filter(Boolean);
  if (!present.length) return "";
  const said = present.length > 1 ? sum + ": " : "";
  return (atLeast.length ? "at least " : "") + said + listed(present);
}

export function counted(count: number, one: string): string {
  if (!count) return "";
  return count + " " + one + (count === 1 ? "" : "s");
}

function listed(parts: string[]): string {
  return parts.filter(Boolean).join(", ");
}
