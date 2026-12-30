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
  Item,
  Session,
} from "../payloads.ts";
import { pullRef } from "./item-rules.ts";
import type { LinePart } from "./line-parts.ts";
import { str } from "./notification-rules.ts";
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

/* What the row of an entry says of its last run. The chip is left out where it says no more than the
   one of the entry. */
export function lastRun({ runs, state }: Pick<DeployEntry, "runs" | "state">): {
  stage: string | null;
  chip: Chip | null;
} | null {
  const run = runs.at(-1);
  if (!run) return null;
  const chip = runChip(run);
  const same = chip?.[1] === deployChip(state)[1];
  return { stage: run.stage || null, chip: same ? null : chip };
}

export function runLabel({ label }: DeployRun): string {
  return label || "Workflow run";
}

/* ---------- the row in the sessions list ---------- */

/* `waiting` alone is what calls for the user; the parts of the line say it as well. */
export type DeploysRow = {
  parts: LinePart[];
  waiting: number;
  current: boolean;
};

/* Null while the board says nothing of the deploys. */
export function deploysRow(
  summary: DeploysSummary | null,
  current: boolean,
): DeploysRow | null {
  if (!summary) return null;
  const { waiting, underWay, offered } = summary;
  const parts = [
    waiting && (waiting === 1 ? "1 waits" : waiting + " wait") + " for you",
    underWay && underWay + " under way",
    offered && offered + " offered",
  ].flatMap((text) => (text ? [{ text }] : []));
  return { parts, waiting, current };
}

/* The sentence for the page of the hub's session, which does not list them; null where none waits for
   the user. A hub to accept is no deployment. */
export function deploymentsWait(summary: DeploysSummary | null): string | null {
  const count =
    summary?.calls.filter(({ kind }) => kind !== "accept").length ?? 0;
  if (!count) return null;
  return count === 1
    ? "A deployment waits for you in Deploys."
    : count + " deployments wait for you in Deploys.";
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

export type HubLine = {
  words: string;
  /** Whether a hub can be started beside it. */
  start: boolean;
  /** Whether the line says what went wrong. */
  trouble: boolean;
};

export function hubLine(hub: DeployHub, now: number): HubLine {
  const line = (words: string, trouble = false): HubLine => ({
    words,
    start: hub.canStart && hub.state !== "starting" && hub.state !== "declared",
    trouble,
  });

  switch (hub.state) {
    case "none":
      if (hub.problem)
        return line("No hub can be started: " + hub.problem, true);
      return line(
        "No hub runs." + (hub.needing ? " " + needing(hub.needing) : ""),
      );
    case "starting":
      return line("Hub starting…");
    case "running":
      return line("Hub: running" + sinceWords(hub, now) + locationWords(hub));
    case "paused":
      return line("Hub: paused");
    case "declared":
      return line("No hub is accepted yet.");
    case "failed":
      return line(hub.problem || "The hub did not start.", true);
    case "keyless":
      return line(
        hub.problem || "This hub has no key of its own; start a fresh one",
        true,
      );
    default:
      return line("Hub: " + hub.state);
  }
}

export function claimWords({ title }: { title?: string }): string {
  return (title ? "Session " + title : "A session") + " says it is the hub";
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

export function deployTitle(target: DeployTarget): string {
  return target.title || deployRef(target);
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

/* The presses that the row of an entry has. One that is under way is called off in its sheet. */
export function rowPressesOf(entry: DeployEntry): PressWords[] {
  return pressesOf(entry).filter(
    ({ press }) => press !== "call_off" || entry.section === "waiting",
  );
}

export function resendable({ can }: DeployEntry): boolean {
  return can.includes("resend");
}

/* ---------- a request for a deploy ---------- */

/* The pull request that a deploy is asked for, whatever offers the press. */
export type DeployTarget = Pick<
  DeployEntry,
  "url" | "repo" | "number" | "title"
>;

/* A request that was sent and that the queue does not show yet. */
export type DeployRequest = DeployTarget & { note: string | null; at: string };

export type QueueShown = Pick<DeploysReply, "entries" | "offers"> & {
  /** The requests for which the queue has no entry. */
  requested: DeployRequest[];
};

/* The queue as it is once the server has taken the requests, which are kept by their address. */
export function withRequests(
  { entries, offers }: Pick<DeploysReply, "entries" | "offers">,
  requests: Record<string, DeployRequest>,
): QueueShown {
  const queued = new Set(entries.map(({ url }) => url));
  const asked = (url: string) => Object.hasOwn(requests, url);
  return {
    entries: entries.map((entry) =>
      asked(entry.url) ? renewed(entry, requests[entry.url]) : entry,
    ),
    offers: offers.filter(({ url }) => !asked(url)),
    requested: Object.values(requests).filter(({ url }) => !queued.has(url)),
  };
}

/* The entry without what was said and done for the deploy before. */
function renewed(
  { id, url, owner, repo, number, title, order, offeredBy }: DeployEntry,
  { note, at }: DeployRequest,
): DeployEntry {
  return {
    id,
    url,
    owner,
    repo,
    number,
    title,
    order,
    state: "requested",
    requestedBy: "owner",
    requestedAt: at,
    ...(offeredBy && { offeredBy }),
    ...(note !== null && { note: { text: note, at } }),
    signals: [],
    runs: [],
    lines: [],
    section: "under_way",
    can: [],
  };
}

/* ---------- a pull request among the items ---------- */

/* What the server says of the pull request of an item: that it can be deployed, and whether its
   session offers it, or how its entry in the queue stands. */
export type ItemDeploy =
  { can: true; offered: boolean } | { can: false; id: string; state: string };

/* Null for an item that has nothing to do with the deploys. */
export function itemDeploy({
  kind,
  deploy,
  deployReady,
}: {
  kind?: unknown;
  deploy?: unknown;
  deployReady?: unknown;
}): ItemDeploy | null {
  if (kind !== "pr" || typeof deploy !== "object" || !deploy) return null;
  const { can, id, state } = deploy as Record<string, unknown>;
  if (can === true) return { can, offered: deployReady === true };
  return typeof id === "string" && id && typeof state === "string"
    ? { can: false, id, state }
    : null;
}

/* Named as the queue names it, by its repository without the owner. */
export function deployTargetOf(
  item: Pick<Item, "url" | "repo" | "number" | "title">,
): DeployTarget {
  const ref = pullRef(item);
  const [, repo, number] = /([^/#]+)#(\d+)$/.exec(ref) ?? [];
  return {
    url: str(item.url),
    repo: repo ?? ref,
    number: number ? Number(number) : null,
    title: str(item.title) || null,
  };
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
