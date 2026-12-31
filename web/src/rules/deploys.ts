/* How the queue of the deploys is worded and ordered on the page. What an entry waits for, where it
   stands and what the user can do with it comes from the server and is only read here. */

import type {
  DeployEntry,
  DeployFollowed,
  DeployHub,
  DeployJob,
  DeployLine,
  DeployOffer,
  DeployReading,
  DeployRun,
  DeploysReply,
  DeploysSummary,
  DeployStanding,
  DeployWaiter,
  Item,
  Session,
} from "../payloads.ts";
import { pullRef } from "./item-rules.ts";
import type { LinePart } from "./line-parts.ts";
import { needsHubWords } from "./needs-hub.ts";
import { str } from "./notification-rules.ts";
import type { RowMark } from "./row-marks.ts";
import {
  agoInSeconds,
  clockText,
  instant,
  tookFor,
  tookShort,
} from "./time-ago.ts";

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

export function deployTitle(
  target: Pick<DeployTarget, "repo" | "number"> & { title?: string | null },
): string {
  return target.title || deployRef(target);
}

/* What the entry waits for, in a sentence; "" where its state says it all. */
export function waitWords({ waits, hold, needs }: DeployEntry): string {
  if (hold) return "Waiting for your signal before: " + hold.before;
  switch (waits) {
    case "asks":
      return "The hub asks about it.";
    case "needs_hub":
      return needsHubWords(needs) || "It needs a hub.";
    case "note_unread":
      return (
        "This hub does not read notes. Deploy without the note, or start a hub whose skill reads " +
        "them."
      );
    default:
      return "";
  }
}

/* ---------- the steps of a deployment ---------- */

const GUESS = "matched by guess";

const JOB_STATE: Record<string, Chip> = {
  ...RUN_STATE,
  skipped: ["", "Skipped"],
  expected: ["", "Expected"],
};

const PASSED_OVER: RowMark = { drawing: "minus", tone: "idle" };

const JOB_MARK: Record<string, RowMark> = {
  expected: { drawing: "dotted", tone: "faint" },
  queued: { drawing: "small-ring", tone: "idle" },
  running: { drawing: "disc", tone: "accent" },
  waiting_approval: { drawing: "pause", tone: "accent" },
  succeeded: { drawing: "check", tone: "good" },
  failed: { drawing: "cross", tone: "bad" },
};

export function jobChip({ state }: DeployJob): Chip {
  return chipOf(JOB_STATE, state);
}

function jobMark({ state }: DeployJob): RowMark {
  return Object.hasOwn(JOB_MARK, state) ? JOB_MARK[state] : PASSED_OVER;
}

/* The length to which a row cuts a text from a repository, which its sheet has whole. */
const ROW_TEXT = 40;

/* Counted in characters, so that no emoji is cut in two. */
export function cutTo(text: string, longest: number): string {
  const characters = [...text];
  return characters.length <= longest
    ? text
    : characters
        .slice(0, longest - 1)
        .join("")
        .trimEnd() + "…";
}

export type Step = {
  name: string;
  mark: RowMark;
  /** How long it took, or has taken; "" where that says nothing. */
  time: string;
  /** What is said beside it or on a line of its own, or "". */
  note: string;
  isExpected: boolean;
};

export type StepsLine = {
  before: Step[];
  /** The step that is never cut away. */
  current: Step;
  after: Step[];
  /** How many runs are not in the line, or "". */
  more: string;
  /** That the run of the line was matched by guess, or "". */
  guess: string;
  /** All of it for a screen reader. */
  sentence: string;
};

/* The states that tell where a deployment is, the most telling first. */
const TELLING = [["running", "waiting_approval"], ["queued"], ["failed"]];

/* The jobs of the one run that tells most, of which a row has room for one line; null where none was
   read. */
export function stepsLine(
  entry: Pick<DeployEntry, "runs" | "finishedAt">,
  now: number,
): StepsLine | null {
  const run = leadingRun(entry.runs);
  if (!run) return null;
  const { jobs, attachedBy } = run;
  const guess = attachedBy === "guess" ? GUESS : "";
  const until = countedTo(entry, now);
  const at = currentOf(jobs);
  /* The current step is said whole. */
  const longestAt = (index: number) => (index === at ? Infinity : ROW_TEXT);
  const steps = jobs.map((job, index) => stepOf(job, until, longestAt(index)));
  const others = entry.runs.length - 1;
  const more = others ? "+" + runCount(others) : "";
  return {
    before: steps.slice(0, at),
    current: steps[at],
    after: steps.slice(at + 1),
    more,
    guess,
    sentence:
      "Steps" +
      (guess ? ", " + guess : "") +
      ": " +
      jobs
        .map((job, index) => spokenStep(job, until, longestAt(index)))
        .join("; ") +
      "." +
      (others ? " And " + runCount(others) + " more." : ""),
  };
}

function runCount(count: number): string {
  return count === 1 ? "1 run" : count + " runs";
}

/* What a row says of the steps that it has no room for on one side of its line, or "". */
export function leftOutWords(count: number, side: "earlier" | "later"): string {
  return count ? `+${count} ${side}` : "";
}

type ReadRun = DeployRun & { jobs: DeployJob[] };

function leadingRun(runs: readonly DeployRun[]): ReadRun | null {
  const read = runs.filter((run): run is ReadRun => !!run.jobs?.length);
  for (const states of TELLING) {
    const telling = read.findLast(({ jobs }) =>
      jobs.some(({ state }) => states.includes(state)),
    );
    if (telling) return telling;
  }
  return read.at(-1) ?? null;
}

function currentOf(jobs: readonly DeployJob[]): number {
  for (const states of TELLING) {
    const at = jobs.findIndex(({ state }) => states.includes(state));
    if (at >= 0) return at;
  }
  return Math.max(
    0,
    jobs.findLastIndex(({ state }) => state !== "expected"),
  );
}

/* `longest` is the length to which the names from the repository are cut. */
function stepOf(job: DeployJob, until: number, longest: number): Step {
  return {
    name: cutTo(job.name, longest),
    mark: jobMark(job),
    time: tookShort(lasted(timesOf(job), until)),
    note: noteOf(job, longest),
    isExpected: job.state === "expected",
  };
}

function noteOf({ state, environment }: DeployJob, longest: number): string {
  if (state === "expected") return "expected";
  if (state !== "waiting_approval") return "";
  return (
    "awaiting approval" +
    (environment ? ": " + cutTo(environment, longest) : "")
  );
}

function spokenStep(job: DeployJob, until: number, longest: number): string {
  const { name, environment } = job;
  const state =
    jobChip(job)[1].toLowerCase() +
    (environment ? " of " + cutTo(environment, longest) : "");
  const took = tookFor(lasted(timesOf(job), until));
  return [cutTo(name, longest), state, took].filter(Boolean).join(", ");
}

type Times = Pick<DeployRun, "startedAt" | "finishedAt">;

/* Nothing for a job whose times do not say how long it worked. */
function timesOf({ state, startedAt, finishedAt }: DeployJob): Times {
  const ended = finishedAt && state !== "skipped";
  return state === "running" || ended ? { startedAt, finishedAt } : {};
}

/* GitHub is no longer read for a finished entry, so nothing in it goes on. */
function countedTo(
  { finishedAt }: Pick<DeployEntry, "finishedAt">,
  now: number,
): number {
  return instant(finishedAt) ?? now;
}

function lasted({ startedAt, finishedAt }: Times, until: number): number {
  const start = instant(startedAt);
  const end = finishedAt ? instant(finishedAt) : until;
  return start === null || end === null ? 0 : Math.max(0, end - start);
}

/* When it began and ended and how long that was; "" where it has no start. */
function timesWords(
  times: Times,
  entry: Pick<DeployEntry, "finishedAt">,
  now: number,
): string {
  const { startedAt, finishedAt } = times;
  const start = startedAt && clockText(startedAt, now);
  if (!start) return "";
  const end = finishedAt && clockText(finishedAt, now);
  const took = tookFor(lasted(times, countedTo(entry, now)));
  return (
    (end ? start + " to " + end : "since " + start) + (took ? ", " + took : "")
  );
}

/* What the sheet says of a job beside its name and its state. */
export function jobWords(
  job: DeployJob,
  entry: DeployEntry,
  now: number,
): string {
  const { state, step, environment } = job;
  return [
    timesWords(timesOf(job), entry, now),
    step && (state === "failed" ? "failed at step " : "at step ") + step,
    environment && "waits for approval of " + environment,
  ]
    .filter(Boolean)
    .join(" · ");
}

const ATTACHED_BY: Record<string, string> = {
  commit: "matched by the merge commit",
  replacement: "took the place of a cancelled run",
  hub: "attached by the hub",
  guess: GUESS,
};

/* What the sheet says of a run that was read, beside its name. */
export function runWords(
  run: DeployRun,
  entry: DeployEntry,
  now: number,
): string {
  const { attachedBy: by } = run;
  const matched = by && (Object.hasOwn(ATTACHED_BY, by) ? ATTACHED_BY[by] : by);
  return [matched, timesWords(run, entry, now)].filter(Boolean).join(" · ");
}

/* An address that a run or a job may be linked to, or null. */
export function githubUrl(url: string | undefined): string | null {
  return url?.startsWith("https://github.com/") ? url : null;
}

/* ---------- where it stands on GitHub ---------- */

/* How long it still takes, rounded up; "" once it should have ended. */
export function leftWords({ eta }: DeployReading, now: number): string {
  const end = instant(eta);
  if (end === null || end <= now) return "";
  const minutes = Math.ceil((end - now) / 60000);
  return "about " + tookFor(minutes * 60000) + " left";
}

/* What a row says where GitHub contradicts the hub. */
export function disagreement(entry: DeployEntry, now: number): string | null {
  return entry.disagrees ? standingLine(entry, now, ROW_TEXT) : null;
}

/* What a row says of a followed pull request, of which no hub says anything. */
export function followedStanding(
  followed: DeployFollowed,
  now: number,
): string | null {
  return onGithub(followed, now, ROW_TEXT);
}

function standingLine(
  entry: DeployEntry,
  now: number,
  longest: number,
): string | null {
  const { state, disagrees } = entry;
  const words = onGithub(entry, now, longest);
  return words && disagrees
    ? `The hub says ${deployChip(state)[1].toLowerCase()} · ${words}`
    : words;
}

/* `longest` is the length to which a name from the repository is cut. */
function onGithub(
  reading: DeployReading,
  now: number,
  longest: number,
): string | null {
  const { standing } = reading;
  return standing
    ? "GitHub: " + standingWords(reading, standing, now, longest)
    : null;
}

function standingWords(
  { pull, firstDeployment }: DeployReading,
  { kind, job, environment, at }: DeployStanding,
  now: number,
  longest: number,
): string {
  const clock = at ? clockText(at, now) : "";
  const time = clock && " " + clock;
  const name = job && cutTo(job, longest);
  switch (kind) {
    case "not_merged":
      return pull?.state === "closed"
        ? "the pull request is closed, not merged"
        : "the pull request is not merged";
    case "merged":
      return "merged" + time + ", no run under way yet";
    case "deploying":
      if (!name) return "the runs are not finished";
      return name + " is running" + (clock && " since " + clock);
    case "gate":
      return (
        (name || "a run") +
        " waits for approval" +
        (environment ? " of " + cutTo(environment, longest) : "")
      );
    case "failed":
      return (name || "a run") + " did not succeed" + time;
    case "done":
      return (
        (firstDeployment ? "all runs found succeeded" : "all runs succeeded") +
        time
      );
    default:
      return kind;
  }
}

/* Why what is shown of GitHub is not renewed; null while it is, and once the time that the sentence
   would name has passed. */
export function notReadWords(
  { notRead }: DeployReading,
  now: number,
): string | null {
  if (!notRead) return null;
  const { why, until } = notRead;
  const end = instant(until);
  const isPause = why === "limit" || why === "slowed";
  if (isPause && end !== null && end <= now) return null;
  const clock = until && clockText(until, now);
  const notUntil =
    "GitHub is not read " + (clock ? "until " + clock : "for now") + ": ";
  switch (why) {
    case "limit":
      return notUntil + "the hourly limit is nearly used.";
    /* GitHub asked for a pause, or refused a read although calls were left. */
    case "slowed":
      return notUntil + "it turned the last read away.";
    case "refused":
      return "GitHub refused the last read.";
    case "timeout":
      return "GitHub did not answer the last read in time.";
    case "no_login":
      return "GitHub is not read: the board has no login for it.";
    case "failed":
      return "The last read of GitHub failed.";
    default:
      return "GitHub could not be read.";
  }
}

/* Whether the cause keeps the board from reading any entry. A pause that GitHub asked for has an end
   and stops every read until then; without one it is over, and only this entry was turned away. */
function stopsAllReads({ notRead }: DeployReading): boolean {
  if (!notRead) return false;
  const { why, until } = notRead;
  return why === "limit" || why === "no_login" || (why === "slowed" && !!until);
}

/* What is said once above the lists, each cause once. */
export function notReadOfAll(
  readings: readonly DeployReading[],
  now: number,
): string[] {
  const words = readings
    .filter(stopsAllReads)
    .flatMap((reading) => notReadWords(reading, now) ?? []);
  return [...new Set(words)];
}

/* What a row says of its own: nothing where the cause is said above the lists. */
export function notReadOfRow(
  reading: DeployReading,
  now: number,
): string | null {
  return stopsAllReads(reading) ? null : notReadWords(reading, now);
}

/* What the sheet says of the entry on GitHub, each in a line of its own. `counted` is the time to
   which its facts are kept, `now` the real one. */
export function githubLines(
  entry: DeployEntry,
  counted: number,
  now: number,
): string[] {
  const { readAt, firstDeployment, ambiguous, runs } = entry;
  const read = readAt && agoInSeconds(readAt);
  const lines = [
    standingLine(entry, counted, Infinity),
    mergeWords(entry, counted),
    notReadWords(entry, now),
    read && "Read from GitHub " + read + ".",
    firstDeployment &&
      "First deployment: no expected steps. Runs started by other runs may be missing until the " +
        "hub attaches them.",
    runs.some(({ attachedBy }) => attachedBy === "guess") &&
      "Runs matched by guess: their workflow was part of the last deployment and their commit " +
        "contains this merge.",
    ambiguous && "One of these runs may belong to another deployment.",
  ];
  return lines.flatMap((line) => (line ? [line] : []));
}

const SHORT_COMMIT = 7;

function mergeWords({ pull }: DeployEntry, now: number): string | null {
  if (pull?.state !== "merged") return null;
  const { mergedAt, mergeCommit } = pull;
  const clock = mergedAt && clockText(mergedAt, now);
  if (!clock && !mergeCommit) return null;
  return (
    "Merged" +
    (clock ? " " + clock : "") +
    (mergeCommit ? " as " + mergeCommit.slice(0, SHORT_COMMIT) : "") +
    "."
  );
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

type Queued = Pick<DeploysReply, "entries" | "offers" | "followed">;

export type QueueShown = Queued & {
  /** The requests for which the queue has no entry. */
  requested: DeployRequest[];
};

/* The queue as it is once the server has taken the requests, which are kept by their address. */
export function withRequests(
  { entries, offers, followed }: Queued,
  requests: Record<string, DeployRequest>,
): QueueShown {
  const queued = new Set(entries.map(({ url }) => url));
  const asked = (url: string) => Object.hasOwn(requests, url);
  return {
    entries: entries.map((entry) =>
      asked(entry.url) ? renewed(entry, requests[entry.url]) : entry,
    ),
    offers: offers.filter(({ url }) => !asked(url)),
    ...(followed && { followed: followed.filter(({ url }) => !asked(url)) }),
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
  ready_to_merge: "Ready to merge",
  gate_waiting: "Gate waiting",
  run_failed: "Run failed",
  finished: "Finished",
};

/* The words before and after the time of the line. */
type Delivery = { before: string; after: string };

const LINE_STATE: Record<string, Delivery> = {
  due: { before: "not sent yet", after: "" },
  sent: { before: "sent", after: ", not confirmed yet" },
  confirmed: { before: "received", after: "" },
  unconfirmed: { before: "sent", after: ", not confirmed" },
};

export function lineWords({
  kind,
  state,
}: DeployLine): Delivery & { what: string } {
  return {
    what: Object.hasOwn(LINE_KIND, kind) ? LINE_KIND[kind] : kind,
    ...(Object.hasOwn(LINE_STATE, state)
      ? LINE_STATE[state]
      : { before: state, after: "" }),
  };
}

/* ---------- the sessions that wait ---------- */

export function waitsForWords(waiter: DeployWaiter): string {
  return "waits until it is " + waiter.for;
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
