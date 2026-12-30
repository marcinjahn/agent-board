/* The rule of which state a session is in and of all that the page shows of it: the state the
   server derives (`derivedState` and `derivedNow` of a session in `GET /api/board`), the work it
   finished (`finishedAt` and `finishedNote`), its start and end, and what went wrong with it. */

import type { Session } from "../payloads.ts";
import type { Delivery } from "./item-rules.ts";

/* A session before any of its fields is checked: one of the board, one that is starting or one
   whose board could not be read. */
type StoredSession = {
  [Field in keyof Session | "starting" | "unreadable"]?: unknown;
};

type Fields = Record<string, unknown>;

export type StateName =
  | "ended"
  | "ending"
  | "starting"
  | "blocked"
  | "quiet"
  | "working"
  | "waiting"
  | "finished"
  | "error"
  | "your_turn"
  | "none";

type Look = {
  label: string;
  headerText?: string;
};

type ShownDelivery = Pick<Delivery, "trouble" | "tone" | "text">;

/* How much of a session waits for the user: `count` is all of it, and `toRead` the reports among
   it. */
export type WaitingCount = { count: number; toRead: number };

export type StateFacts = WaitingCount & {
  ended: boolean;
  ending: "ending" | "failed" | null;
  over: boolean;
  needsYou: number;
  deliveries: ShownDelivery[];
  now: number;
};

export type Trouble = { text: string; tone: Exclude<Delivery["tone"], ""> };

export type ShownState = Required<Look> &
  WaitingCount & {
    state: StateName;
    trouble: Trouble | null;
    since: string;
    heard: string;
    result: string;
  };

var QUIET_AFTER_MIN = 30;

var DERIVED_STATES: unknown[] = ["working", "blocked", "your_turn"];

/* What is shown of each state, without its time. `headerText` is there only where it is not the
   label. */
var STATES: Record<StateName, Look> = {
  ended: { label: "Ended", headerText: "Session ended" },
  ending: { label: "Ending…" },
  starting: { label: "Starting" },
  blocked: { label: "Blocked in the terminal" },
  quiet: { label: "Working, no word" },
  working: { label: "Claude is working" },
  waiting: { label: "Waiting for you" },
  finished: { label: "Finished" },
  error: {
    label: "Stopped on an error",
    headerText: "Your turn: the last turn stopped on an error",
  },
  your_turn: { label: "Your turn" },
  none: { label: "", headerText: "Idle" },
};

/* What is added to the words of a stop on an error, for each kind of API error that has something
   to add. A Map, as the kind is whatever the board sends. */
var ERROR_CLAUSES = new Map<unknown, string>([
  ["rate_limit", "the rate limit was reached"],
  ["server_error", "the API had an error or was overloaded"],
  ["authentication_failed", "the sign-in failed"],
  ["oauth_org_not_allowed", "the organisation does not allow this sign-in"],
  ["account_on_hold", "the account is on hold"],
  ["billing_error", "there is a billing problem"],
  ["invalid_request", "the API refused the request"],
  ["model_not_found", "the model was not found"],
  ["max_output_tokens", "the answer reached the output limit"],
  ["cloud_credential_error", "the cloud credentials could not be loaded"],
]);

function object(value: unknown): Fields {
  return value && typeof value === "object" ? (value as Fields) : {};
}

function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}

/* The time in milliseconds, or NaN for a missing or unreadable one, which makes every comparison
   with it false. */
function time(iso: unknown): number {
  return typeof iso === "string" ? Date.parse(iso) : NaN;
}

/* The session's derived state, or an empty object when it has none the page knows. */
function derivedOf(session: StoredSession): Fields {
  var derived = object(session.derivedState);
  return DERIVED_STATES.indexOf(derived.state) === -1 ? {} : derived;
}

/* The latest time at which something was heard of `session`, NaN when none can be read. */
function heardAt(session: StoredSession): number {
  return [
    session.updatedAt,
    object(session.derivedState).since,
    object(session.derivedNow).at,
  ].reduce<number>(function (latest, iso) {
    var at = time(iso);
    return isNaN(at) || at < latest ? latest : at;
  }, NaN);
}

function isQuiet(session: StoredSession, now: number): boolean {
  return now - heardAt(session) > QUIET_AFTER_MIN * 60 * 1000;
}

/* The first state that applies; the derived ones follow in derivedStateOf(). */
function stateOf(session: StoredSession, facts: StateFacts): StateName {
  if (facts.ended) return "ended";
  if (isOver(session, facts)) return "none";
  if (facts.ending === "ending") return "ending";
  if (session.starting === true) return "starting";
  return derivedStateOf(session, facts);
}

function derivedStateOf(session: StoredSession, facts: StateFacts): StateName {
  var derived = derivedOf(session);
  if (derived.state === "blocked") return "blocked";
  if (derived.state === "working")
    return isQuiet(session, facts.now) ? "quiet" : "working";
  if (derived.state !== "your_turn") return "none";
  if (isStoppedOnError(derived)) return "error";
  if (facts.needsYou > 0) return "waiting";
  if (text(session.finishedAt)) return "finished";
  return "your_turn";
}

/* Whether the derived state of a session says that its turn stopped on an API error. */
function isStoppedOnError(derivedState: unknown): boolean {
  var derived = object(derivedState);
  return derived.state === "your_turn" && derived.reason === "error";
}

/* What the derived state of such a stop says of the kind of error, undefined where it has nothing
   to add. */
function errorClause(derivedState: unknown): string | undefined {
  return ERROR_CLAUSES.get(object(derivedState).errorKind);
}

/* The words of such a stop, with what kind of error it was where that is known. */
function errorLook(derivedState: unknown): Required<Look> {
  var clause = errorClause(derivedState);
  var said = clause ? ": " + clause : "";
  var look = STATES.error;
  return {
    label: look.label + said,
    headerText: (look.headerText || look.label) + said,
  };
}

/* Whether it is a starting session whose terminal may not be connected again. */
function isOver(session: StoredSession, facts: StateFacts): boolean {
  return session.starting === true && !!facts.over;
}

function isTroubled(
  delivery: ShownDelivery,
): delivery is ShownDelivery & Trouble {
  return delivery.trouble && delivery.tone !== "";
}

function troubledDelivery(deliveries: ShownDelivery[]): Trouble | null {
  var troubled = (deliveries || []).filter(isTroubled);
  var bad = troubled.filter(function (delivery) {
    return delivery.tone === "bad";
  });
  return bad[0] || troubled[0] || null;
}

/* What went wrong with the session, the first that applies, or null. After the end the items
   themselves say what became of an answer. */
function troubleOf(session: StoredSession, facts: StateFacts): Trouble | null {
  if (!facts.ended && isOver(session, facts)) return null;
  if (text(session.unreadable))
    return { text: "This board could not be read", tone: "bad" };
  if (facts.ended) return null;
  var delivery = troubledDelivery(facts.deliveries);
  if (delivery) return { text: delivery.text, tone: delivery.tone };
  if (facts.ending === "failed")
    return { text: "Could not be ended", tone: "bad" };
  return null;
}

/* The outcome of finished work. While Claude works again it is that of earlier work. */
function resultOf(session: StoredSession, facts: StateFacts): string {
  if (!facts.ended && derivedOf(session).state === "working") return "";
  return text(session.finishedAt) ? text(session.finishedNote) : "";
}

function heardOf(session: StoredSession): string {
  var at = heardAt(session);
  return isNaN(at) ? "" : new Date(at).toISOString();
}

function sinceOf(session: StoredSession, state: StateName): string {
  return ["ended", "ending", "starting", "none"].indexOf(state) === -1
    ? text(derivedOf(session).since)
    : "";
}

/* Which state `session` is in and what the page shows of it. No field of the session is taken to
   be well formed. `facts` is what the page knows beside it:
   `ended`: the page takes the session for ended. `ending`: "ending" while it is being ended,
   "failed" when that failed, else null. `over`: the terminal of this starting session may not be
   connected again. `needsYou`: how many decision and action items the user still owes it.
   `count`: the number shown, which has the mirrored items and the reports to read too, and
   `toRead`: those reports alone; neither decides the state. `deliveries`: what ItemRules says of
   the deliveries of its items, without the nulls. `now`: the time in milliseconds.
   The answer is `{state, label, headerText, count, toRead, trouble, since, heard, result}`:
   `state` is a name in STATES; `label` is its text where the session is named and `headerText` the
   one in the header; `trouble` is `{text, tone}` or null; `since` is when the derived state began,
   or empty; `heard` is when the session was last heard of, or empty; `result` is the outcome of
   finished work, empty when there is none. It is the session's own words, so it is inserted as
   text, never as HTML. */
function shown(session: unknown, facts: StateFacts): ShownState {
  var known: StoredSession = object(session);
  var state = stateOf(known, facts);
  var look = state === "error" ? errorLook(known.derivedState) : STATES[state];
  return {
    state: state,
    label: look.label,
    headerText: look.headerText || look.label,
    count: facts.count,
    toRead: facts.toRead,
    trouble: troubleOf(known, facts),
    since: sinceOf(known, state),
    heard: heardOf(known),
    result: resultOf(known, facts),
  };
}

/* The state in words where nothing else says it: a state without a label has those of the header. */
function stateWords(state: Pick<ShownState, "label" | "headerText">): string {
  return state.label || state.headerText;
}

/* Whether the state itself is that the session goes on only when the user does something. */
function waitsForUser(state: StateName): boolean {
  return state === "waiting" || state === "blocked" || state === "error";
}

export {
  errorClause,
  errorLook,
  isStoppedOnError,
  shown,
  stateWords,
  waitsForUser,
};
