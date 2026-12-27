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
};

export type UnreadableBoard = { id: string; error: string; live: boolean };

export type StartingSession = {
  name: string;
  location: SessionLocation;
  directory: string;
  windowNotice?: string;
};

export type ViewName = "initiative" | "deployments";

export type Session = {
  id: string;
  /** How many items wait for the user. */
  needsYou: number;
  live: boolean;
  controllable: boolean;
  items: Item[];

  /** Only while the session is controllable, as `cwd`. */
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
  excerpt?: string;
  /** What the start had to tell about the session's window, until the user dismisses it. */
  windowNotice?: string;

  derivedState?: unknown;
  archived?: unknown;
  updatedAt?: unknown;
  finishedAt?: unknown;
  finishedNote?: unknown;
};

export type Ending =
  | { state: "ending" }
  | { state: "ended" }
  | { state: "failed"; reason: string };

export type Item = {
  id: string;
  /** Whether what the user gave back or requested is still to reach the session. */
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
    how: "answered" | "approved" | "dismissed" | "rejected" | "denied_or_dismissed" | "closed";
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
  current: CurrentPhase | null;
  currentCount: number;
  problem: PlanProblem | null;
};

export type CurrentPhase = {
  id: string;
  title: string | null;
  done: number;
  total: number;
  split: boolean;
  changed?: string;
  says?: Says;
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
  says: Says;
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
  says: Says;
};

/* Of a start. */

export type CageMode = "auto" | "default" | "accept-edits" | "plan" | "dont-ask" | "bypass";

/** `GET /api/start`: what may be started. */
export type StartReply = {
  available: boolean;
  /** `null` when a start is available. */
  reason: string | null;
  windowManager: "umbriel" | "plain" | null;
  startNotice: string | null;
  sessionOutput: string | null;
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
export type DirectoriesReply = { path: string; parent: string | null; directories: string[] };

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

/* Of an image, `POST /api/sessions/{sid}/images`. */

export type ImageMediaType = "image/png" | "image/jpeg" | "image/gif" | "image/webp";

export type ImageReply = { path: string; type: ImageMediaType; bytes: number };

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
  | { held: true; id: string; needsYou: boolean; turnEnded: boolean; reports?: boolean };

/** Any answer that is not a success. */
export type Refusal = {
  error: string;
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
