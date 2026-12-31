/* What the server sends. `tests/fixtures/payloads/` holds answers the server really made, and each
   of them has to fit its type here.

   A field is `unknown` when it is passed on as a board file holds it, which may be anything. */

export type SessionLocation = "host" | "cage";

/* Of a board, `GET /api/board`. */

export type BoardReply = {
  sessions: Session[];
  unreadable: UnreadableBoard[];
  /** From a session id that lost its link to the one that took it over. */
  moved: Record<string, string>;
  starting: StartingSession[];
  images: { maxBytes: number; types: ImageMediaType[] };
  command: string;
  /** Left out while there is no entry, no offer and no hub to accept, and by an older server. */
  deploys?: DeploysSummary;
};

export type UnreadableBoard = { id: string; error: string; live: boolean };

export type StartingSession = {
  name: string;
  location: SessionLocation;
  directory: string;
  windowNotice?: string;
  /** Only of a session that was started without a window. */
  withoutWindow?: true;
};

/* "deployments" has no view module: a session declares it to say that it is the deploy hub. */
export type ViewName = "initiative" | "deployments";

export type Session = {
  id: string;
  /** How many items wait for the user. */
  needsYou: number;
  live: boolean;
  controllable: boolean;
  items: Item[];

  /** What `agent-board attach` takes. Only while the session is controllable, as `location` and
      `cwd`. */
  name?: string;
  location?: SessionLocation;
  cwd?: string;
  displayedTitle?: string;
  derivedNow?: { text: string; at: string };
  ending?: Ending;
  images?: true;
  views?: ViewName[];
  declaredViews?: ViewName[];
  initiative?: InitiativeSummary;
  mirroredItems?: MirroredItem[];
  /** Whether the session takes a typed delivery. Only while it is live. */
  takesMessages?: boolean;
  /** The last messages sent through the server, the oldest first. A restart forgets them. */
  messages?: TypedMessage[];
  excerpt?: string;
  /** What the start had to tell about the session's window, until the user dismisses it. */
  windowNotice?: string;
  /** The word of the session tag, absent where there is none. */
  tag?: string;
  pause?: Pause;
  silenced?: Silence;
  /** Only while the session is not live and is being started again. */
  resuming?: ResumedStartUnderWay;
  resumeFailed?: ResumedStartFailed;

  derivedState?: unknown;
  archived?: unknown;
  updatedAt?: unknown;
  finishedAt?: unknown;
  finishedNote?: unknown;
};

/* A message without its text, which the server never gives back. */
export type TypedMessage = {
  id: string;
  state: "sending" | "delivered" | "failed" | "unconfirmed";
  /** Why it failed. */
  error?: string;
};

export type Ending =
  | { state: "ending" }
  | { state: "ended" }
  | { state: "failed"; reason: string };

export type Pause = {
  state: "pausing" | "paused" | "resuming";
  forced: boolean;
  /** Drawn as they are. Those of a resumed start stand here in place of the pause's own. */
  words: string;
  /** The first press of this pause. */
  askedAt: string;
  pausedAt?: string;
  resumeAskedAt?: string;
  /** Whether the message waits for what is open in the terminal. */
  held?: boolean;
  heldBy?: "dialog";
  /** Whether the message was not seen to arrive. */
  unseen?: boolean;
  workingAgain?: { since: string; noticeDue?: boolean };
  notRunning?: boolean;
  /** How many background tasks still ran when the last turn ended. */
  backgroundRunning?: number;
};

export type Silence = { since: string };

export type ResumedStartUnderWay = {
  /** Of its starting session, null until that is known. */
  name: string | null;
  words: string;
};

export type ResumedStartFailed = { reason: string; words: string };

export type Item = {
  id: string;
  /** Whether what the user gave back is still to reach the session. */
  pending?: true;
  typed?: "sending" | "delivered" | "failed" | "unconfirmed";

  kind?: unknown;
  status?: unknown;
  title?: unknown;
  /** What a report says, which the board's payload has only while the report is open. */
  body?: unknown;
  /** How a report is marked: "warning" or nothing. */
  tone?: unknown;
  why?: unknown;
  unblocks?: unknown;
  url?: unknown;
  note?: unknown;
  recommended?: unknown;
  linkLabel?: unknown;
  order?: unknown;
  options?: unknown;
  commands?: unknown;
  user?: unknown;
  /** Left out of an item written before items had it. */
  createdAt?: unknown;
  updatedAt?: unknown;
  resolvedAt?: unknown;
  seq?: unknown;

  automatic?: unknown;
  prState?: unknown;
  prStateRead?: unknown;
  checks?: unknown;

  repo?: unknown;
  number?: unknown;

  /** Of a pull request: whether it can be deployed, or how its entry in the queue stands. */
  deploy?: unknown;
  /** Whether the session offers its pull request for a deploy. */
  deployReady?: unknown;

  /** These four are of an item of the kind "deploy", which the page draws nowhere. */
  deployState?: unknown;
  runs?: unknown;
  requestSeq?: unknown;
  requestedAt?: unknown;
};

export type MirroredItem = {
  id: string;
  kind: "question" | "plan" | "permission";
  openedAt: string;
  subagent?: true;
  callId?: string;
  questions?: MirroredQuestion[];
  tool?: string;
  description?: string;
  /** Left out while the dialog is open. */
  ended?: {
    how:
      | "answered"
      | "approved"
      | "dismissed"
      | "rejected"
      | "denied_or_dismissed"
      | "closed";
    at: string;
    answers?: { question: string; answer: string }[];
  };
};

export type MirroredQuestion = {
  question: string;
  options: { label: string; description?: string }[];
};

/* Of an initiative: the summary comes with its session, the detail from
   `GET /api/sessions/{sid}/initiative`. */

export type InitiativeSummary = {
  slug: string;
  stamp: string;
  total: number;
  /** How many phases have a status, which is any text a plan holds. */
  counts: Record<string, number>;
  groups?: PhaseGroups;
  current: CurrentPhase | null;
  currentCount: number;
  problem: PlanProblem | null;
};

/** How many phases are in each of the groups that the page shows; together all of them. */
export type PhaseGroups = {
  waiting: number;
  work: number;
  next: number;
  completed: number;
};

export type CurrentPhase = {
  id: string;
  title: string | null;
  done: number;
  total: number;
  split: boolean;
  changed?: string;
  says?: PhaseSays;
};

export type PlanProblem = {
  reason: string;
  since: string;
  /** When what is shown in spite of the problem was read. */
  readAt?: string;
};

export type Says = {
  text: string;
  mark: "done" | "running" | "waiting" | "open" | "warn" | "other";
};

export type PhaseSays = Says & {
  /** Only what the phase's status and tasks do not tell, with titles uncut. Empty when that is
      nothing; an earlier server leaves it out. */
  short?: string;
};

/** Of a task's call that runs, or a report that is not recorded yet, both or neither. An earlier
    server leaves them out. */
export type TaskSays = Says & {
  /** The sentence without how long that has lasted, which `text` ends with. */
  short?: string;
  /** Since when it lasts. */
  since?: string;
};

export type InitiativeDetail = {
  slug: string;
  stamp: string;
  changed?: string;
  leftOut: LeftOut | null;
  problem: PlanProblem | null;
  phases: Phase[];
};

export type LeftOut = { entries: number; fields: number };

export type Phase = {
  id: string;
  title: string | null;
  status: string | null;
  blockedBy: string[];
  upstreamGate: string | null;
  branch: string | null;
  prUrl: string | null;
  commitUrl: string | null;
  tasks: PhaseTask[] | null;
  changed?: string;
  leftOut: LeftOut | null;
  /** The reason alone, unlike the `problem` of the whole plan. */
  problem: string | null;
  problemSince?: string;
  readAt?: string;
  startedAt?: string | null;
  completedAt?: string | null;
  description?: string | null;
  /** On a completed phase whose end is known, perhaps only roughly: for the order, not to show. */
  ended?: string;
  /** The ids of the phases it waits for, on a phase that is not completed. */
  waitsFor?: string[];
  /** When its split into tasks started, only while it is being split. */
  splitStartedAt?: string;
  says: PhaseSays;
};

export type PhaseTask = {
  id: string;
  title: string | null;
  type: string | null;
  model: string | null;
  status: string | null;
  blockedBy: string[];
  outcome: string | null;
  decision: string | null;
  startedAt?: string | null;
  completedAt?: string | null;
  description?: string | null;
  /** What came of it, as its session recorded it. */
  result?: string | null;
  says: TaskSays;
};

/* Of what was done for a task or a phase of the initiative, each from a route of its own below
   `GET /api/sessions/{sid}/initiative/phases/{phase}`. */

/** One of the texts `Known`, or one that a newer server has added. */
type OrNewer<Known extends string> = Known | (string & {});

/** `GET …/tasks/{task}/timeline`: what the agents of a task did. */
export type TaskTimeline = {
  /** Changes with everything the answer says. */
  stamp: string;
  /** Whether the session reports what its agents do. */
  reports: boolean;
  /** With "off" the server keeps neither commands nor the names of files. */
  setting: OrNewer<"full" | "off">;
  /** Whether an agent is known to have worked on the task. */
  tied: boolean;
  now: (Says & { since?: string }) | null;
  lastEventAt?: string;
  waitsOn: WaitsOn | null;
  calls: CallCounts;
  launches: number;
  agents: AgentCounts & { taskAgents: number };
  lines: TimelineLine[];
  /** How many calls the server has let go of, which no line tells of. */
  callsNotKept: number;
  /** What `?before=` takes for the lines before these; `null` when there are none. */
  earlier: string | null;
};

export type WaitsOn = {
  kind: OrNewer<"permission" | "record">;
  since: string;
  /** What asks for a permission. */
  tool?: string;
  description?: string;
};

export type CallCounts = {
  edits: number;
  commands: number;
  /** Of the commands; missing while the session does not report every call. */
  failedCommands?: number;
  readsAndSearches: number;
  others: number;
};

export type AgentCounts = {
  helpers: number;
  sum: number;
  /** Why there may be more; empty when the counts are exact. */
  atLeast: OrNewer<
    | "openLaunch"
    | "notEveryCallReported"
    | "startNotSeen"
    | "tooManyAgents"
    | "begunAnew"
  >[];
};

export type TimelineLine = {
  kind: OrNewer<
    | "edit"
    | "command"
    | "launch"
    | "call"
    | "reads"
    | "launchedAgain"
    | "helper"
    | "resumed"
    | "unreadable"
  >;
  at: string;
  text: string;
  durationMs?: number;
  agent?: string;
  /** On the line of a helper, the helper that launched it; missing when the task's own agent did,
      or when that is not known. */
  launchedBy?: string;
  /** How many calls in a row the line stands for; its marks are those of the last one. */
  count?: number;
  marks: OrNewer<
    | "running"
    | "failed"
    | "interrupted"
    | "denied"
    | "refused"
    | "unknown"
    | "outsideWorkspace"
  >[];
  command?: { text: string; cut?: boolean };
  /** The file's path within its workspace. */
  file?: string;
};

/** `GET …/agents`: how many agents worked for a phase. */
export type PhaseAgents = AgentCounts & {
  stamp: string;
  coordinatingAgents: number;
  agentsOfTasks: number;
};

/** `GET …/tasks/{task}/changes`: the files a task has changed. */
export type TaskChangesAnswer =
  { changes: TaskChanges } | { unavailable: ChangesUnavailable };

/** `GET …/changes`: the files a phase has changed, and which task changed which. */
export type PhaseChangesAnswer =
  { changes: PhaseChanges } | { unavailable: ChangesUnavailable };

/** `GET …/changes/file?path=`, of a task or a phase: one file that was on request. */
export type ChangedFileAnswer =
  { file: ChangedFile } | { unavailable: ChangesUnavailable };

export type FileList = {
  files: ChangedFile[];
  /** How many files the list leaves out. */
  moreFiles: number;
  sum: ChangesSum;
};

export type TaskChanges = FileList & {
  from: OrNewer<"workingFiles" | "commit">;
  subject?: string;
  url?: string;
};

export type PhaseChanges = FileList & {
  /** The subject of the last commit. */
  endsAt: string;
  compareUrl?: string;
  /** By commit; one without a `task` belongs to none that is known. */
  tasks: (FileList & { task?: string; subject: string; url?: string })[];
};

export type ChangesSum = {
  files: number;
  added: number;
  removed: number;
  /** How many of the files have no line counts. */
  uncounted: number;
};

export type ChangedFile = {
  path: string;
  /** Where a renamed file was. */
  oldPath?: string;
  change: OrNewer<"added" | "modified" | "deleted" | "renamed" | "typeChanged">;
  added?: number;
  removed?: number;
  diff: FileDiff;
};

export type FileDiff = {
  state: OrNewer<
    "shown" | "folded" | "onRequest" | "tooLarge" | "binary" | "notShown"
  >;
  /** Of a diff that is shown. */
  text?: string;
  /** The sizes of a binary file in bytes. */
  before?: number;
  after?: number;
  /** Why a diff is not shown. */
  reason?: OrNewer<
    "denied" | "filtered" | "submodule" | "conflict" | "directory" | "notRead"
  >;
};

export type ChangesUnavailable = {
  kind: OrNewer<
    | "notStarted"
    | "timedOut"
    | "failed"
    | "hasConflict"
    | "switchedOff"
    | "busy"
    | "cannotBeRead"
    | "notRecorded"
  >;
  reason?: OrNewer<
    | "gitTooOld"
    | "privateDirectoryOpen"
    | "nothingKnown"
    | "commitNotFound"
    | "commitAmbiguous"
    | "baseNotRecorded"
    | "baseDoesNotFit"
  >;
};

/* Of a start. */

export type CageMode =
  "auto" | "default" | "accept-edits" | "plan" | "dont-ask" | "bypass";

/** `GET /api/start`: what may be started. */
export type StartReply = {
  /** Whether a start with a window is. */
  available: boolean;
  /** `null` when a start is available. */
  reason: string | null;
  windowManager: "umbriel" | "plain" | null;
  startNotice: string | null;
  /** Whether a start that does not say opens a window. */
  openWindow?: boolean;
  withoutWindow?: { available: boolean; reason: string | null };
  sessionOutput: string | null;
  /** Where a session can be started here, the usual one first. */
  locations: SessionLocation[];
  cageModes: CageMode[];
  defaultCageMode: CageMode;
  recentDirectories: string[];
  home: string | null;
};

/** `POST /api/start`. */
export type StartedReply = { name: string; warning?: string };

/** `GET /api/start/{name}`. */
export type StartingSessionReply = {
  sid: string | null;
  directory: string | null;
  running: boolean;
};

/** `GET /api/directories`. */
export type DirectoriesReply = {
  path: string;
  parent: string | null;
  directories: string[];
};

/* Of pausing, resuming and silencing a session. */

/** `GET /api/session-controls`, which can be 10 s old. */
export type SessionControlsReply = {
  sessions: Record<string, SessionControls>;
};

/** What can be done with one session. The members after `why` are only there for one that is not
    live. */
export type SessionControls = {
  pausable: boolean;
  /** Why it is not pausable. */
  why?: OrNewer<"not_live" | "not_launched" | "takes_no_messages">;
  resumable?: boolean;
  whyNotResumable?: OrNewer<
    "resuming" | "running" | "no_record" | "directory_gone" | "no_conversation"
  >;
  /** Where it can be started again. */
  locations?: SessionLocation[];
  /** Where it ran. */
  location?: SessionLocation;
  directory?: string;
};

/** `POST /api/sessions/{sid}/pause`. */
export type PauseReply = { pause: Pause };

/** `POST /api/sessions/{sid}/resume`: `null` when a pause that was never typed simply ended. */
export type ResumeReply = { pause: Pause | null };

/** `POST /api/sessions/{sid}/resumed-start`. */
export type ResumedStartReply = StartedReply;

/** `POST /api/pauses`. */
export type PauseAllReply = {
  asked: PausedSession[];
  /** Those whose message waits for a question in the terminal. */
  held: PausedSession[];
  notReached: (PausedSession & {
    reason: string;
    kind: OrNewer<"not_answering" | "not_saved">;
  })[];
  leftAlone: {
    idle: number;
    alreadyPaused: number;
    cannotBePaused: number;
    starting: number;
  };
};

export type PausedSession = { sid: string; title: string | null };

/** `POST /api/sessions/{sid}/ending` on a paused session that is not live. */
export type PauseEndedReply = { pauseEnded: true };

/** `POST /api/sessions/{sid}/window`. */
export type SessionWindowReply = {
  window: {
    outcome: OrNewer<"opened" | "waiting" | "alreadyOpen">;
    /** Where it opened, if the placement knows. */
    output?: string;
    workspace?: string;
    newWorkspace?: boolean;
    /** When the session output could not be used. */
    fallback?: {
      configured: string;
      reason: OrNewer<"notConnected" | "poweredOff">;
      used: string;
      usedIdentity?: string;
    };
    /** All of it in a sentence. */
    says: string;
  };
};

/* Of the board's addresses, `GET /api/addresses`. */

export type AddressesReply = {
  addresses: Address[];
  publicAddressesAllowed: boolean;
  wildcardConfigured: boolean;
};

export type Address = {
  address: string;
  kind: "loopback" | "listen address" | "host name";
  class?: "private" | "tailnet" | "public";
  url?: string;
  listening?: boolean;
  problem?: string;
  nameCheck?: "pending" | "passed" | "other addresses" | "not answered";
  qrCode?: string;
  phoneLink?: true;
};

/* Of the usage of the subscriptions, `GET /api/usage`. */

export type UsageReply = { enabled: false } | UsageTold;

/** The answer while the usage is read. Without a reading it has no accounts. */
export type UsageTold = {
  enabled: true;
  state: OrNewer<
    "no_reading_yet" | "not_available" | "stale" | "no_accounts" | "ok"
  >;
  reason?: string;
  intervalMinutes: number;
  activeWithinMinutes?: number;
  warnAtPercent?: number;
  readSecondsAgo?: number;
  accounts?: UsageAccount[];
  accountsLeftOut?: number;
};

export type UsageAccount = {
  label: string;
  status: OrNewer<
    | "ok"
    | "stale"
    | "error"
    | "sign_in_needed"
    | "no_credentials"
    | "api_key"
    | "unknown"
  >;
  reason?: string;
  ageSeconds?: number;
  active?: boolean;
  roseSecondsAgo?: number;
  fiveHour?: UsageWindow;
  sevenDay?: UsageWindow;
};

export type UsageWindow =
  { ended: true } | { ended?: never; percent?: number; resetsAt?: string };

/* Of the machine's CPU and memory, `GET /api/machine`. */

export type MeterState = OrNewer<"ok" | "measuring" | "not_available">;

export type MachineReply = {
  cpu: {
    state: MeterState;
    percent?: number;
    history: { at: string; percent: number }[];
  };
  memory: {
    state: MeterState;
    usedBytes?: number;
    totalBytes?: number;
    history: { at: string; usedBytes: number }[];
  };
  sessions: {
    state: MeterState;
    list: MachineSession[];
    other?: UsedResources;
  };
};

export type MachineSession = UsedResources & {
  sessionId: string;
  state: OrNewer<"ok" | "measuring" | "cannot_be_read">;
};

export type UsedResources = { cpuPercent?: number; memoryBytes?: number };

/* Of an image, `POST /api/sessions/{sid}/images`. */

export type ImageMediaType =
  "image/png" | "image/jpeg" | "image/gif" | "image/webp";

export type ImageReply = { path: string; type: ImageMediaType; bytes: number };

/* Of the deploys. */

/** What `GET /api/board` says of them. */
export type DeploysSummary = {
  /** Another one whenever the answer of `GET /api/deploys` would be another. */
  stamp: string;
  /** How many of `calls` there are. */
  waiting: number;
  underWay: number;
  offered: number;
  calls: DeployCall[];
};

/** One thing of the deploys that waits for the user. */
export type DeployCall = {
  key: string;
  kind: OrNewer<
    "held" | "failed" | "asks" | "needs_hub" | "note_unread" | "accept"
  >;
  id?: string;
  repo?: string;
  number?: number;
  /** As the entry's `needs`. */
  needs?: DeployNeed;
};

/** What something on GitHub asks a hub for while there is none. */
export type DeployNeed = OrNewer<"ready_to_merge" | "gate" | "failed">;

/** `GET /api/deploys`. */
export type DeploysReply = {
  stamp: string;
  hub: DeployHub;
  entries: DeployEntry[];
  /** Pull requests whose session offers them for a deploy. */
  offers: DeployOffer[];
  /** Pull requests that are not queued and are followed because a session waits for them. */
  followed?: DeployFollowed[];
};

export type DeployHub = {
  state: OrNewer<
    | "none"
    | "starting"
    | "running"
    | "paused"
    | "declared"
    | "failed"
    | "keyless"
  >;
  sid?: string;
  title?: string;
  location?: SessionLocation;
  since?: string;
  /** How many entries wait for a hub. */
  needing: number;
  canStart: boolean;
  problem?: string;
  /** The session that says it is the hub and waits to be accepted. */
  toAccept?: { sid: string; title?: string };
  /** What the accepted hub declared that it reads. */
  notes?: true;
  lines?: true;
};

export type DeployEntry = DeployReading & {
  id: string;
  url: string;
  owner: string;
  repo: string;
  number: number | null;
  title: string | null;
  order: number;
  state: OrNewer<
    | "requested"
    | "queued"
    | "merging"
    | "deploying"
    | "needs_you"
    | "succeeded"
    | "failed"
    | "cancelled"
  >;
  requestedBy: OrNewer<"owner" | "hub">;
  requestedAt: string;
  finishedAt?: string;
  /** The session that offered the pull request. */
  offeredBy?: string;
  note?: { text: string; at: string };
  /** What the hub waits before, in its own words. */
  hold?: { before: string; since: string };
  signals: { at: string; before: string }[];
  runs: DeployRun[];
  hubNote?: string;
  /** The item in which the hub asks about the entry. */
  question?: { sid: string; item: string };
  lines: DeployLine[];
  section: OrNewer<"waiting" | "under_way" | "deployed">;
  waits?: OrNewer<"held" | "failed" | "asks" | "needs_hub" | "note_unread">;
  can: OrNewer<
    "note" | "go_on" | "call_off" | "give_up" | "deploy_again" | "resend"
  >[];
  /** What a hub is needed for, where `waits` is `needs_hub` and something on GitHub asks for one. */
  needs?: DeployNeed;
  /** The sessions that wait for the pull request. */
  waiting?: DeployWaiter[];
};

/** A pull request that is followed for the sessions in `waiting`. */
export type DeployFollowed = DeployReading & {
  url: string;
  owner: string;
  repo: string;
  number: number;
  title?: string;
  waiting: DeployWaiter[];
  runs?: DeployRun[];
};

export type DeployWaiter = {
  sid: string;
  title?: string;
  for: OrNewer<"merged" | "deployed">;
  since: string;
};

/** What was read of a pull request and its deployment on GitHub. */
export type DeployReading = {
  pull?: {
    state: OrNewer<"open" | "merged" | "closed">;
    mergeCommit?: string;
    mergedAt?: string;
  };
  standing?: DeployStanding;
  /** Whether `standing` contradicts `state` for more than a moment. */
  disagrees?: true;
  /** When it should end. */
  eta?: string;
  /** Whether no deployment of the repository was known when it began. */
  firstDeployment?: true;
  /** Whether one of its runs may be another entry's. */
  ambiguous?: true;
  readAt?: string;
  /** Why there is no newer reading. */
  notRead?: {
    why: OrNewer<
      "limit" | "slowed" | "refused" | "timeout" | "no_login" | "failed"
    >;
    until?: string;
  };
};

/** Where a deployment stands on GitHub. */
export type DeployStanding = {
  kind: OrNewer<
    "not_merged" | "merged" | "deploying" | "gate" | "failed" | "done"
  >;
  job?: string;
  environment?: string;
  at?: string;
};

export type DeployRun = {
  url?: string;
  /** `label` and `stage` are the hub's words. */
  label?: string;
  state?: string;
  stage?: string;
  /** The one of its workflow. Only a run that was read on GitHub has it and what follows. */
  name?: string;
  /** Not there for the run that an entry is itself. */
  attachedBy?: OrNewer<"commit" | "replacement" | "hub" | "guess">;
  startedAt?: string;
  finishedAt?: string;
  /** Those that are only expected come last. */
  jobs?: DeployJob[];
};

export type DeployJob = {
  name: string;
  state: OrNewer<
    | "expected"
    | "queued"
    | "running"
    | "waiting_approval"
    | "succeeded"
    | "failed"
    | "skipped"
    | "cancelled"
  >;
  url?: string;
  startedAt?: string;
  finishedAt?: string;
  /** The step of the job that it is at, or that failed. */
  step?: string;
  /** Whose approval it waits for. */
  environment?: string;
};

/** A line that the board types to the hub. */
export type DeployLine = {
  kind: OrNewer<
    | "requested"
    | "note_changed"
    | "go_on"
    | "called_off"
    | "ready_to_merge"
    | "gate_waiting"
    | "run_failed"
    | "finished"
  >;
  state: OrNewer<"due" | "sent" | "confirmed" | "unconfirmed">;
  at: string;
  ref?: number;
  /** The run that a line about a gate or a failure is about. */
  url?: string;
};

export type DeployOffer = {
  sid: string;
  item: string;
  url: string;
  owner: string;
  repo: string;
  number: number;
  title: string;
};

/** What each change of one entry answers: null for an entry that is gone. */
export type DeployEntryReply = { entry: DeployEntry | null };

/** `POST /api/deploys/hub/start` and `/accept`. */
export type DeployHubReply = { hub: DeployHub };

/* Of push notifications. */

/** `GET /api/push`. */
export type PushReply =
  | { on: false; reason: string; maySubscribe: false; reasonNot: string }
  | { on: true; publicKey: string; maySubscribe: true }
  | { on: true; publicKey: string; maySubscribe: false; reasonNot: string };

/** `POST /api/push/subscriptions`. */
export type PushSubscriptionReply = { id: string };

/** `POST /api/push/subscriptions/check`. */
export type PushCheckReply =
  | { held: false }
  /* A server from before reports sends no `reports`. */
  | {
      held: true;
      id: string;
      needsYou: boolean;
      turnEnded: boolean;
      reports?: boolean;
    };

/* Of paired devices. */

/** `POST /api/pairing-codes`. */
export type PairingCodeReply = {
  code: string;
  expiresInSeconds: number;
  /** Opens the board with the code filled in. It names loopback without an https address. */
  link: string;
  /** The SVG text of the QR code of `link`, only with an https address. */
  qrCode?: string;
};

/** `POST /api/pairing-codes/redeem`. */
export type RedeemReply = { token: string; name: string };

/** `POST /api/terminal-tickets`. */
export type TerminalTicketReply = { ticket: string; expiresInSeconds: number };

/** Any answer that is not a success. */
export type Refusal = {
  error: string;
  /** Which refusal it is, where the page tells them apart. */
  kind?: string;
  /** What a session that ended at once had printed. */
  output?: string;
  /** The session that registered under the name asked for. */
  sid?: string;
};

/** A text message of the terminal's WebSocket. */
export type TerminalMessage =
  | { type: "reset" }
  | { type: "size"; cols: number; rows: number }
  | { type: "responder"; responder: boolean }
  | {
      type: "sizeFact";
      /** Higher with each change of the owner or the size. */
      generation: number;
      /** This page, another one, or no page: a desktop terminal or nobody. */
      owner: "you" | "page" | "none";
      cols: number;
      rows: number;
      /** The `seq` of the latest `wantSize` of this connection that is answered, or 0. */
      answered: number;
      outcome: "applied" | "refused" | "notYet";
    }
  | { type: "ended"; exitCode?: number }
  | { type: "alive" };
