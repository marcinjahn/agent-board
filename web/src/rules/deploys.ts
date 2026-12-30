/* How the queue of the deploys is worded and ordered on the page. What an entry waits for, where it
   stands and what the user can do with it comes from the server and is only read here. */

import type {
  DeployEntry,
  DeployHub,
  DeployLine,
  DeployOffer,
  DeployRun,
  DeploysReply,
  DeploysSummary,
  Session,
} from "../payloads.ts";
import { clockText } from "./time-ago.ts";

export type Chip = [tone: string, text: string];

const DEPLOY_STATE: Record<string, Chip> = {
  requested: ["", "Requested"],
  queued: ["", "Queued"],
  merging: ["accent", "Merging"],
  deploying: ["accent", "Deploying"],
  needs_you: ["warn", "Needs you"],
  succeeded: ["ok", "Deployed"],
  failed: ["bad", "Failed"],
  cancelled: ["", "Cancelled"],
};

const RUN_STATE: Record<string, Chip> = {
  queued: ["", "Queued"],
  running: ["accent", "Running"],
  waiting_approval: ["accent", "Awaiting approval"],
  succeeded: ["ok", "Succeeded"],
  failed: ["bad", "Failed"],
  cancelled: ["", "Cancelled"],
};

export function deployChip(state: string): Chip {
  return chipOf(DEPLOY_STATE, state);
}

export function runChip({ state }: DeployRun): Chip | null {
  return state ? chipOf(RUN_STATE, state) : null;
}

/* A state that is not known is shown as it is written. */
function chipOf(states: Record<string, Chip>, state: string): Chip {
  return Object.hasOwn(states, state) ? states[state] : ["", state];
}

export function runLabel({ label }: DeployRun): string {
  return label || "Workflow run";
}

/* ---------- the row in the sessions list ---------- */

/* `waiting` alone is what calls for the user; the words say it as well. */
export type DeploysRow = { words: string; waiting: number; current: boolean };

/* Null while the board says nothing of the deploys. */
export function deploysRow(
  summary: DeploysSummary | null,
  current: boolean,
): DeploysRow | null {
  if (!summary) return null;
  const { waiting, underWay, offered } = summary;
  const words = [
    waiting && (waiting === 1 ? "1 waits" : waiting + " wait") + " for you",
    underWay && underWay + " under way",
    offered && offered + " offered",
  ];
  return { words: words.filter(Boolean).join(" · "), waiting, current };
}

/* ---------- the hub ---------- */

/* What the header of a hub's session says beside its title. */
export const HUB_LABEL = "Deploy hub";

/* Whether the session says that it is the hub, which it does by declaring this view. */
export function isDeployHub({
  declaredViews,
}: Pick<Partial<Session>, "declaredViews">): boolean {
  return !!declaredViews?.includes("deployments");
}

export type HubSession = { sid: string; name: string };

export type HubLine = {
  words: string;
  /** The hub's session, where the line leads to one. */
  session: HubSession | null;
  press: "start" | "accept" | null;
  /** Whether the line says what went wrong. */
  trouble: boolean;
};

export function hubLine(hub: DeployHub, now: number): HubLine {
  const session = hub.sid
    ? {
        sid: hub.sid,
        name:
          (hub.state !== "declared" && hub.title) || "Open the hub's session",
      }
    : null;
  const start = hub.canStart ? "start" : null;
  const line = (
    words: string,
    press: HubLine["press"] = start,
    trouble = false,
  ): HubLine => ({ words, session, press, trouble });

  switch (hub.state) {
    case "none":
      if (hub.problem)
        return line("No hub can be started: " + hub.problem, start, true);
      return line(
        "No hub runs." + (hub.needing ? " " + needing(hub.needing) : ""),
      );
    case "starting":
      return line("Hub starting…", null);
    case "running":
      return line("Hub: running" + sinceWords(hub, now) + locationWords(hub));
    case "paused":
      return line("Hub: paused");
    case "declared":
      return line(
        (hub.title ? "Session " + hub.title : "A session") +
          " says it is the hub",
        hub.sid ? "accept" : null,
      );
    case "failed":
      return line(hub.problem || "The hub did not start.", start, true);
    case "keyless":
      return line(
        hub.problem || "This hub has no key of its own; start a fresh one",
        start,
        true,
      );
    default:
      return line("Hub: " + hub.state);
  }
}

function needing(count: number): string {
  return count === 1
    ? "1 deployment needs one."
    : count + " deployments need one.";
}

function sinceWords({ since }: DeployHub, now: number): string {
  const clock = since && clockText(since, now);
  return clock ? " since " + clock : "";
}

function locationWords({ location }: DeployHub): string {
  if (location === "cage") return ", in a cage";
  return location === "host" ? ", on the host" : "";
}

/* ---------- the sections ---------- */

export type Sections = {
  waiting: DeployEntry[];
  underWay: DeployEntry[];
  /** The one finished last comes first. */
  deployed: DeployEntry[];
};

/* An entry in a section that is not known stands under way, so that none is out of sight. */
export function sectionsOf({
  entries,
}: Pick<DeploysReply, "entries">): Sections {
  const deployed = entries.filter(({ section }) => section === "deployed");
  const finished = ({ finishedAt, requestedAt }: DeployEntry) =>
    finishedAt ?? requestedAt;
  return {
    waiting: entries.filter(({ section }) => section === "waiting"),
    underWay: entries.filter(
      ({ section }) => section !== "waiting" && section !== "deployed",
    ),
    deployed: deployed.sort((one, other) =>
      finished(other).localeCompare(finished(one)),
    ),
  };
}

const DEPLOYED_SHOWN = 5;

/* What of the deployed entries is listed, and how many more there are. */
export function deployedShown(
  deployed: readonly DeployEntry[],
  whole: boolean,
): { shown: readonly DeployEntry[]; more: number } {
  const shown = whole ? deployed : deployed.slice(0, DEPLOYED_SHOWN);
  return { shown, more: deployed.length - shown.length };
}

/* ---------- an entry ---------- */

export function deployRef({
  repo,
  number,
}: Pick<DeployEntry | DeployOffer, "repo" | "number">): string {
  return number === null ? repo : repo + "#" + number;
}

export function deployTitle(entry: DeployEntry): string {
  return entry.title || deployRef(entry);
}

/* What the entry waits for, in a sentence; "" where its state says it all. */
export function waitWords({ waits, hold }: DeployEntry): string {
  if (hold) return "Waiting for your signal before: " + hold.before;
  switch (waits) {
    case "asks":
      return "The hub asks about it.";
    case "needs_hub":
      return "It needs a hub.";
    case "note_unread":
      return (
        "This hub does not read notes. Deploy without the note, or start a hub whose skill reads " +
        "them."
      );
    default:
      return "";
  }
}

/* ---------- what the user can do with an entry ---------- */

export type EntryPress =
  "go_on" | "without_note" | "deploy_again" | "call_off" | "give_up" | "resend";

export type PressWords = {
  press: EntryPress;
  label: string;
  /** What is asked before a press that ends the entry. */
  question?: string;
};

export const NOT_STOPPED = "A pipeline that runs is not stopped.";

/* The presses of an entry in the order in which they stand. "Send again" is among the lines, see
   `resendable()`. */
export function pressesOf(entry: DeployEntry): PressWords[] {
  const { can, waits } = entry;
  const ref = deployRef(entry);
  const presses: PressWords[] = [];
  if (can.includes("go_on")) presses.push({ press: "go_on", label: "Go on" });
  if (waits === "note_unread" && can.includes("note"))
    presses.push({ press: "without_note", label: "Deploy without the note" });
  if (can.includes("deploy_again"))
    presses.push({ press: "deploy_again", label: "Deploy again" });
  if (can.includes("call_off"))
    presses.push({
      press: "call_off",
      label: "Call off",
      question: `Call off ${ref}?`,
    });
  if (can.includes("give_up"))
    presses.push({
      press: "give_up",
      label: "Give up",
      question: `Give up ${ref}?`,
    });
  return presses;
}

export function resendable({ can }: DeployEntry): boolean {
  return can.includes("resend");
}

/* ---------- the lines typed to the hub ---------- */

const LINE_KIND: Record<string, string> = {
  requested: "Request",
  note_changed: "Changed note",
  go_on: "Go on",
  called_off: "Call off",
};

const LINE_STATE: Record<string, string> = {
  due: "not sent yet",
  sent: "sent, not confirmed yet",
  confirmed: "received",
  unconfirmed: "sent, but not confirmed",
};

export function lineWords({ kind, state }: DeployLine): {
  what: string;
  delivery: string;
} {
  return {
    what: Object.hasOwn(LINE_KIND, kind) ? LINE_KIND[kind] : kind,
    delivery: Object.hasOwn(LINE_STATE, state) ? LINE_STATE[state] : state,
  };
}

/* ---------- the note ---------- */

export const NOTE_MAX = 500;

/* The count is of use only near the limit. */
const NOTE_COUNTED_FROM = 450;

/* As the server counts: an emoji is one character, though two units of a string. */
function noteLength(text: string): number {
  return [...text].length;
}

export function noteFits(text: string): boolean {
  return noteLength(text) <= NOTE_MAX;
}

/* "" while the note is far from the limit. */
export function noteCount(text: string): string {
  const length = noteLength(text);
  return length < NOTE_COUNTED_FROM ? "" : `${length} of ${NOTE_MAX}`;
}

/* Null for no note. Any other text is sent as typed. */
export function noteSent(text: string): string | null {
  return text.trim() ? text : null;
}
