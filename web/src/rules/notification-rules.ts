/* The rules of which browser notifications are due, from a session as `GET /api/board` has it on,
   and of what needs the user in one and what they have to read there. The page keeps the
   browser's side: the stored switches and record, the timer and the notifications themselves. The
   server makes the same notices from the same payload (`crates/board-core/src/notices.rs`); the cases in `web/tests/fixtures/notices/`
   hold both to them.

   A notice is what one session may notify of in one kind, or one call of the deployments, whose
   `sid` is the word their place has in the address and whose `title` names the deployment:
   `{sid, title, kind, keys, entries}`.
   `entries` are what can make it new, `{key, id, of, detail}` each, one of an item also with its
   `createdAt` and `seq`, and `keys` are all the keys it is known by. The record holds, for every
   tab of the origin, each key a tab has shown or notified of and when. A key is known when the tab
   saw it at its previous poll or the record holds it. */

import * as ItemRules from "./item-rules.ts";
import * as MirroredItems from "./mirrored-items.ts";
import {
  isSilenced,
  pausedAndSilenced,
  pauseOf,
} from "./paused-and-silenced.ts";
import { DEPLOYS } from "./fragment.ts";
import { needsHubWords } from "./needs-hub.ts";
import { errorClause, errorLook, isStoppedOnError } from "./session-state.ts";
import type { DeployCall, Item, Session } from "../payloads.ts";
import type { StoredItem } from "./item-rules.ts";
import type { Switches } from "./push-rules.ts";

export type NoticeKind =
  | "items"
  | "reports"
  | "blocked"
  | "error"
  | "turn"
  | "workingAgain"
  | "deploy";

/* What tells how long an item waits. */
type WaitingFacts = Pick<StoredItem, "createdAt" | "seq">;

/* What an entry is of, which the heading of its notification says. `block` is a block that the
   board knows no dialog of. */
type Subject =
  | "decision"
  | "action"
  | "report"
  | "question"
  | "plan"
  | "permission"
  | "block"
  | "error"
  | "turn"
  | "workingAgain"
  | "deployHeld"
  | "deployFailed"
  | "deployAsks"
  | "deployNeedsHub"
  | "deployReadyNeedsHub"
  | "deployGateNeedsHub"
  | "deployFailureNeedsHub"
  | "deployNoteUnread"
  | "hubToAccept";

/* `detail` is what the notification says after the session's title, left out when the title says
   enough. */
type Said = { of: Subject; detail?: string };

type Entry = { key: string; id: string } & Said & WaitingFacts;

type NoticeItem = { id: string } & Said & WaitingFacts;

export type Notice = {
  sid: string;
  title: string;
  kind: NoticeKind;
  keys: string[];
  entries: Entry[];
};

export type NoticeSession = {
  id: string;
  title: string;
  ended?: boolean;
  items: NoticeItem[];
  reports: NoticeItem[];
  derivedState?: unknown;
  mirrored: ({ id: string } & Said)[];
  silenced?: true;
  paused?: true;
  /** When the pause was asked for under which it works again, once that is to be told. */
  workingAgain?: string;
};

type DerivedState = { state?: unknown; since?: unknown; reason?: unknown };

export type NoticeRecord = Record<string, number>;

type KeySet = Record<string, true>;

export type PollInput = {
  previous: Notice[] | null;
  current: Notice[];
  record: NoticeRecord;
  kinds: NoticeKind[];
  hidden: boolean;
  startedAt: number;
  now: number;
};

export type SettleInput = {
  waiting: Notice[];
  current: Notice[];
  record: NoticeRecord;
  kinds: NoticeKind[];
  hidden: boolean;
  now: number;
};

export type ShownNotice = {
  heading: string;
  body: string;
  tag: string;
  sid: string;
  view: "control" | null;
  item: string | null;
};

var ITEMS: NoticeKind = "items";
var REPORTS: NoticeKind = "reports";
var BLOCKED: NoticeKind = "blocked";
var ERROR: NoticeKind = "error";
var TURN: NoticeKind = "turn";
var WORKING_AGAIN: NoticeKind = "workingAgain";
var DEPLOY: NoticeKind = "deploy";

var HEADINGS: Record<Subject, string> = {
  decision: "Decision to make",
  action: "Action to take",
  report: "Report to read",
  question: "Question to answer",
  plan: "Plan to approve",
  permission: "Permission to give",
  block: "Blocked in the terminal",
  error: errorLook(null).label,
  turn: "Turn ended",
  workingAgain: "Paused, but working again",
  deployHeld: "Deploy waits for your signal",
  deployFailed: "Deploy failed",
  deployAsks: "Deploy needs you",
  deployNeedsHub: "Deploy needs a hub",
  deployReadyNeedsHub: needsHubWords("ready_to_merge"),
  deployGateNeedsHub: needsHubWords("gate"),
  deployFailureNeedsHub: needsHubWords("failed"),
  deployNoteUnread: "This hub does not read notes",
  hubToAccept: "A session says it is the deploy hub",
};
/* What each kind of call of the deployments is of. */
var CALL_SUBJECTS = new Map<string, Subject>([
  ["held", "deployHeld"],
  ["failed", "deployFailed"],
  ["asks", "deployAsks"],
  ["needs_hub", "deployNeedsHub"],
  ["note_unread", "deployNoteUnread"],
  ["accept", "hubToAccept"],
]);
/* What a call for a missing hub is of where it says what the hub is needed for. */
var NEED_SUBJECTS = new Map<string, Subject>([
  ["ready_to_merge", "deployReadyNeedsHub"],
  ["gate", "deployGateNeedsHub"],
  ["failed", "deployFailureNeedsHub"],
]);

function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}

/* A field of the payload as the page writes it. */
function str(value: unknown): string {
  return typeof value === "string" ? value : value == null ? "" : String(value);
}

function isEnded(session: Pick<Session, "live">): boolean {
  return !session.live;
}

function onBoard(session: Pick<Session, "live" | "archived">): boolean {
  return !session.archived && !isEnded(session);
}

function displayedTitle(session: Pick<Session, "displayedTitle">): string {
  return str(session.displayedTitle) || "Untitled session";
}

function isOpen(item: StoredItem): boolean {
  return item.status !== "done" && item.status !== "dropped";
}

function isOpenActionOrDecision(item: StoredItem): boolean {
  return (item.kind === "action" || item.kind === "decision") && isOpen(item);
}

function openActionsAndDecisions<One extends StoredItem>(items: One[]): One[] {
  return items
    .filter(isOpenActionOrDecision)
    .sort(ItemRules.byOrderThenWaitingTime);
}

function isUnreadReport(item: StoredItem): boolean {
  return item.kind === "report" && isOpen(item);
}

function isNotHandedBack(item: StoredItem): boolean {
  return !ItemRules.handedBack(item);
}

/* What needs the user: open actions and decisions not yet handed back. */
function needsYou<One extends StoredItem>(items: One[]): One[] {
  return openActionsAndDecisions(items).filter(isNotHandedBack);
}

/* The unread reports the user has not replied to. They are to be read, not decided, so they are no
   part of needsYou(). */
function reportsToRead<One extends StoredItem>(items: One[]): One[] {
  return items
    .filter(isUnreadReport)
    .filter(isNotHandedBack)
    .sort(ItemRules.byOrderThenWaitingTime);
}

function noticeItem(item: Item): NoticeItem {
  return {
    id: item.id,
    of:
      item.kind === "decision" || item.kind === "action" ? item.kind : "report",
    detail: str(item.title),
    createdAt: item.createdAt,
    seq: item.seq,
  };
}

/* A session of the payload, with its stored `items`, as notices() takes it. */
function noticeInput(
  session: Omit<Session, "needsYou" | "controllable">,
  items: Item[] | undefined,
): NoticeSession {
  var ended = !onBoard(session);
  var pause = pauseOf(session);
  /* Whether the notice is due hangs on neither the group nor the count. */
  var due = pausedAndSilenced(session, { group: "", count: 0 }).noticeDue;
  return {
    id: session.id,
    title: displayedTitle(session),
    ended: ended,
    items: needsYou(items || []).map(noticeItem),
    reports: reportsToRead(items || []).map(noticeItem),
    derivedState: session.derivedState,
    mirrored: MirroredItems.open(session, ended).map(function (item) {
      return { id: item.id, ...MirroredItems.asked(item) };
    }),
    ...(isSilenced(session) && { silenced: true }),
    ...(pause && { paused: true }),
    ...(pause &&
      due && { workingAgain: new Date(pause.askedAt).toISOString() }),
  };
}

function keyOf(entry: Entry): string {
  return entry.key;
}

function notice(
  session: NoticeSession,
  kind: NoticeKind,
  entries: Entry[],
  otherKeys: string[],
): Notice {
  return {
    sid: session.id,
    title: session.title,
    kind: kind,
    keys: otherKeys.concat(entries.map(keyOf)),
    entries: entries,
  };
}

function itemNotice(
  session: NoticeSession,
  kind: NoticeKind,
  items: NoticeItem[],
): Notice | null {
  var entries = items.map(function (item) {
    return {
      key: session.id + "/" + item.id,
      id: item.id,
      of: item.of,
      detail: item.detail || "Untitled item",
      createdAt: item.createdAt,
      seq: item.seq,
    };
  });
  return entries.length ? notice(session, kind, entries, []) : null;
}

/* The key of the block itself is known together with those of its mirrored items, so a block whose
   items the server forgot in a restart is not new. */
function blockedNotice(
  session: NoticeSession,
  derived: DerivedState,
): Notice | null {
  var since = text(derived.since);
  if (derived.state !== "blocked" || !since) return null;
  var key = session.id + "/blocked/" + since;
  if (!session.mirrored.length)
    return notice(session, BLOCKED, [{ key: key, id: since, of: "block" }], []);
  var entries = session.mirrored.map(function (item) {
    return { key: session.id + "/" + item.id, ...item };
  });
  return notice(session, BLOCKED, entries, [key]);
}

/* A notice of the turn that is over, known by when that was. */
function overNotice(
  session: NoticeSession,
  kind: NoticeKind,
  since: string,
  said: Said,
): Notice {
  var key = session.id + "/" + kind + "/" + since;
  return notice(session, kind, [{ key: key, id: since, ...said }], []);
}

function errorNotice(
  session: NoticeSession,
  derived: DerivedState,
): Notice | null {
  var since = text(derived.since);
  if (!isStoppedOnError(derived) || !since) return null;
  var clause = errorClause(derived);
  return overNotice(session, ERROR, since, {
    of: "error",
    ...(clause && { detail: clause }),
  });
}

function turnNotice(
  session: NoticeSession,
  derived: DerivedState,
): Notice | null {
  var since = text(derived.since);
  if (derived.state !== "your_turn" || derived.reason !== "finished" || !since)
    return null;
  return overNotice(session, TURN, since, { of: "turn" });
}

/* Known by the time of the pause, so that one pause is told of once however often it works again. */
function workingAgainNotice(session: NoticeSession): Notice | null {
  var askedAt = session.workingAgain;
  if (!askedAt) return null;
  var entry: Entry = {
    key: session.id + "/workingAgain/" + askedAt,
    id: askedAt,
    of: "workingAgain",
  };
  return notice(session, WORKING_AGAIN, [entry], []);
}

/* The notices of a board, in the order of its sessions. A session is what input() makes of one:
   `{id, title, ended, items, reports, derivedState, mirrored}`: `items` are the stored items that
   need the user and `reports` those the user has to read, `{id, of, detail, createdAt, seq}` each,
   `detail` being the item's title; `derivedState` is the payload's, if any; `mirrored` are the open
   mirrored items, oldest first, `{id, of, detail}`. A silenced session gives none. A paused one
   tells nothing of a turn that is over, whether it ended, as the user asked for that, or stopped
   on an error. */
function notices(sessions: NoticeSession[]): Notice[] {
  var all: (Notice | null)[] = [];
  sessions.forEach(function (session) {
    if (session.ended || session.silenced) return;
    var derived: DerivedState = session.derivedState || {};
    all.push(
      itemNotice(session, ITEMS, session.items),
      itemNotice(session, REPORTS, session.reports),
      blockedNotice(session, derived),
      session.paused ? null : errorNotice(session, derived),
      session.paused ? null : turnNotice(session, derived),
      workingAgainNotice(session),
    );
  });
  return all.filter(Boolean) as Notice[];
}

/* The notices of what the owner is called for among the deployments, one for each call. They are of
   no session, so none that is silenced takes them away. A call of a kind that is not known here
   has none. */
function noticesOfDeploys(calls: DeployCall[]): Notice[] {
  return calls.flatMap(function (call) {
    var of = subjectOfCall(call);
    if (!call.key || !of) return [];
    return [
      {
        sid: DEPLOYS,
        title: deploymentOf(call) || "Deploys",
        kind: DEPLOY,
        keys: [call.key],
        entries: [{ key: call.key, id: call.id || "", of: of }],
      },
    ];
  });
}

function subjectOfCall(call: DeployCall): Subject | undefined {
  var of = CALL_SUBJECTS.get(call.kind);
  return of === "deployNeedsHub"
    ? (NEED_SUBJECTS.get(str(call.needs)) ?? of)
    : of;
}

/* The repository and number of the deployment a call is about, empty for a call about none. */
function deploymentOf(call: DeployCall): string {
  return str(call.repo) + (call.number == null ? "" : " #" + call.number);
}

/* The kinds that are on. `switches`: `needsYou` for items, blocks, stops on an error, paused
   sessions that work again and deployments that wait, `turnEnded` for ended turns, `reports` for
   reports. */
function kindsOn(switches: Partial<Switches>): NoticeKind[] {
  return (
    switches.needsYou ? [ITEMS, BLOCKED, ERROR, WORKING_AGAIN, DEPLOY] : []
  ).concat(switches.turnEnded ? [TURN] : [], switches.reports ? [REPORTS] : []);
}

function ofKinds(all: Notice[], kinds: NoticeKind[]): Notice[] {
  return all.filter(function (one) {
    return kinds.indexOf(one.kind) !== -1;
  });
}

function keySet(all: Notice[]): KeySet {
  var keys: KeySet = Object.create(null);
  all.forEach(function (one) {
    one.keys.forEach(function (key) {
      keys[key] = true;
    });
  });
  return keys;
}

function entryKeySet(all: Notice[]): KeySet {
  var keys: KeySet = Object.create(null);
  all.forEach(function (one) {
    one.entries.forEach(function (entry) {
      keys[entry.key] = true;
    });
  });
  return keys;
}

function copyOf(record: NoticeRecord): NoticeRecord {
  return Object.assign(Object.create(null), record);
}

/* The notices with only the entries `isDue` picks, without those that have none left. */
function withEntries(
  all: Notice[],
  isDue: (entry: Entry) => boolean,
): Notice[] {
  return all
    .map(function (one) {
      return Object.assign({}, one, { entries: one.entries.filter(isDue) });
    })
    .filter(function (one) {
      return one.entries.length > 0;
    });
}

/* What one poll leads to: `{record, settle}`, the record to write, null for none, and the notices
   to hand to settle() after the settle time. `input` is `{previous, current, record, kinds,
   hidden, startedAt, now}`: the notices of the previous poll, null at the first, and of this one,
   each of every kind whether on or not, so that switching a kind on notifies of nothing old; the
   kinds that are on; whether the page is hidden; when the fetch of this board began and the time
   now, in milliseconds. */
function poll(input: PollInput): {
  record: NoticeRecord | null;
  settle: Notice[];
} {
  if (!input.kinds.length) return { record: null, settle: [] };
  var record = copyOf(input.record);
  var current = keySet(input.current);
  var on = ofKinds(input.current, input.kinds);
  /* Only entries older than this board can be judged by it: a newer one may be for something
     another tab saw after this board was fetched. */
  Object.keys(record).forEach(function (key) {
    if (!current[key] && !(record[key] >= input.startedAt)) delete record[key];
  });
  if (!input.hidden) {
    Object.keys(keySet(on)).forEach(function (key) {
      if (!(key in record)) record[key] = input.now;
    });
    return { record: record, settle: [] };
  }
  if (!input.previous) return { record: record, settle: [] };
  var previous = keySet(input.previous);
  return {
    record: record,
    settle: withEntries(on, function (entry) {
      return !previous[entry.key] && !(entry.key in record);
    }),
  };
}

/* What is left of the notices a poll gave after the settle time: `{record, raise}`, the record to
   write, null for none, and the notices to raise. A hidden tab can poll before a visible tab in
   another window has recorded something new, so only what still holds and nobody has recorded by
   then is raised. `input` is `{waiting, current, record, kinds, hidden, now}`, `current` being
   the notices of the latest poll. */
function settle(input: SettleInput): {
  record: NoticeRecord | null;
  raise: Notice[];
} {
  if (!input.kinds.length || !input.hidden) return { record: null, raise: [] };
  var record = copyOf(input.record);
  /* By entry, so that a block whose mirrored item came after it is left to the item's notice. */
  var current = entryKeySet(input.current);
  var due = withEntries(ofKinds(input.waiting, input.kinds), function (entry) {
    return current[entry.key] && !(entry.key in record);
  });
  due.forEach(function (one) {
    /* Of items and reports only those notified of: another tab may be about to notify of the
       others. */
    var keys = isOfItems(one) ? one.entries.map(keyOf) : one.keys;
    keys.forEach(function (key) {
      record[key] = input.now;
    });
  });
  return { record: record, raise: due };
}

/* Whether every entry of the notice is a stored item of the session. */
function isOfItems(one: Notice): boolean {
  return one.kind === ITEMS || one.kind === REPORTS;
}

/* Whether the notification counts the entries instead of saying one of them. Several dialogs are
   not counted: of those the last is said. */
function countsEntries(one: Notice): boolean {
  return isOfItems(one) && one.entries.length > 1;
}

function heading(one: Notice): string {
  var count = one.entries.length;
  if (!countsEntries(one)) return HEADINGS[one.entries[count - 1].of];
  if (one.kind === REPORTS) return count + " reports to read";
  var allAre = function (of: Subject) {
    return one.entries.every(function (entry) {
      return entry.of === of;
    });
  };
  if (allAre("decision")) return count + " decisions to make";
  if (allAre("action")) return count + " actions to take";
  return count + " items need you";
}

function body(one: Notice): string {
  var last = one.entries[one.entries.length - 1];
  return !countsEntries(one) && last.detail
    ? one.title + ": " + last.detail
    : one.title;
}

/* The item a notice is about: of several, the one that has waited longest. For a notice of the
   deployments it is the queue entry. */
function itemOf(one: Notice): string | null {
  if (one.kind === DEPLOY) return one.entries[0].id || null;
  if (!isOfItems(one)) return null;
  return one.entries.slice().sort(ItemRules.byWaitingTime)[0].id;
}

/* What a notice's tag has after the session. A deployment goes by the key of its call, so that one
   that is held anew does not replace the notification of its last hold. */
function tagRest(one: Notice): string {
  if (one.kind === DEPLOY) return one.keys.join(",");
  var ids = one.entries
    .map(function (entry) {
      return String(entry.id);
    })
    .sort()
    .join(",");
  return one.kind === ITEMS ? ids : one.kind + " " + ids;
}

/* What the browser is given for a notice to raise: `{heading, body, tag, sid, view, item}`.
   `heading` says what the notification is for, `body` names the session or the deployment, with the
   detail where there is one. The tag lets a second tab that raises the same notification replace the first one.
   `view` is the view a click opens, null for the one remembered for the session, and `item` the item it is about, null
   for a notice that is of none. */
function shown(one: Notice): ShownNotice {
  return {
    heading: heading(one),
    body: body(one),
    tag: "agent-board " + one.sid + " " + tagRest(one),
    sid: one.sid,
    view: one.kind === BLOCKED ? "control" : null,
    item: itemOf(one),
  };
}

export {
  str,
  isEnded,
  onBoard,
  displayedTitle,
  isOpen,
  openActionsAndDecisions,
  needsYou,
  reportsToRead,
  noticeInput as input,
  notices,
  noticesOfDeploys,
  kindsOn,
  poll,
  settle,
  shown,
};
