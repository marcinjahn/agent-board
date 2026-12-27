/* The page's rules on items: which command blocks and answer options an item shows, what its copy
   controls copy and are called, what a search looks through, how the pull requests divide into those
   still to merge and those finished, and what became of the answer the user gave on an item or of the
   deployment requested of it. An item is whatever a stored board holds, so no field is taken to be
   well formed. */

import type { Item } from "../payloads.ts";

/* An item before any of its fields is checked. */
export type StoredItem = { [Field in keyof Item]?: unknown };

type Fields = Record<string, unknown>;

export type Numbered<One> = { item: One; n: number };

export type PullRequests<One> = {
  toMerge: Numbered<One>[];
  finished: { item: One; n: string }[];
};

export type CommandBlock = { label: string; text: string };

export type AnswerOption = { label: string; detail: string };

export type ControlLabel = { text: string; name: string | null };

export type CopyControl = { key: string; text: string; idle: ControlLabel };

export type BlockControl = CopyControl & { label: string };

type TypedState = NonNullable<Item["typed"]>;

type Said = { tone: "" | "warn" | "bad"; text: string; sendAgain?: boolean };

export type Delivery = Required<Said> & {
  typed: TypedState | null;
  trouble: boolean;
};

function isRecord(value: unknown): value is Fields {
  return !!value && typeof value === "object";
}

function record(value: unknown): Fields {
  return isRecord(value) ? value : {};
}

/* An object is no text: converting one can even throw, when the stored JSON names its own
   `toString`. */
function str(value: unknown): string {
  return value == null || typeof value === "object" ? "" : String(value);
}

function orderOf(item: StoredItem): number {
  return Number(str(item.order)) || 0;
}

function byOrder(a: StoredItem, b: StoredItem): number {
  return orderOf(a) - orderOf(b) || str(a.id).localeCompare(str(b.id));
}

/* What waits longer first. An item without a creation time was written before items had one, so it
   is older than any that has; the number of its last write is all that tells its age. */
function byWaitingTime(a: StoredItem, b: StoredItem): number {
  var aTime = typeof a.createdAt === "string" ? a.createdAt : null;
  var bTime = typeof b.createdAt === "string" ? b.createdAt : null;
  var byTime = 0;
  if (aTime === null && bTime === null) byTime = seqOf(a) - seqOf(b);
  else if (aTime === null) byTime = -1;
  else if (bTime === null) byTime = 1;
  else if (aTime !== bTime) byTime = aTime < bTime ? -1 : 1;
  return byTime || str(a.id).localeCompare(str(b.id));
}

function byOrderThenWaitingTime(a: StoredItem, b: StoredItem): number {
  return orderOf(a) - orderOf(b) || byWaitingTime(a, b);
}

function seqOf(item: StoredItem): number {
  return Number.isInteger(item.seq) ? Number(item.seq) : 0;
}

function finishedAt(item: StoredItem): string {
  return str(item.resolvedAt) || str(item.updatedAt);
}

/* Numbers each entry by its place in the full list, so searching never renumbers. */
function numbered<One>(
  items: One[],
  matches: (item: One) => boolean,
): Numbered<One>[] {
  return items
    .map(function (item, index) {
      return { item: item, n: index + 1 };
    })
    .filter(function (entry) {
      return matches(entry.item);
    });
}

function isClosed(item: StoredItem): boolean {
  return item.status === "done" || item.status === "dropped";
}

function isFinishedPr(item: unknown): boolean {
  var it: StoredItem = record(item);
  return (
    it.kind === "pr" &&
    (isClosed(it) || it.prState === "merged" || it.prState === "closed")
  );
}

function finishedMark(item: StoredItem): string {
  if (item.prState === "merged") return "✓";
  if (item.prState === "closed") return "×";
  return item.status === "done" ? "✓" : "×";
}

function latestFirst(a: StoredItem, b: StoredItem): number {
  return (
    finishedAt(b).localeCompare(finishedAt(a)) ||
    str(a.id).localeCompare(str(b.id))
  );
}

function pullRequests<One extends StoredItem>(
  items: One[],
  matches: (item: One) => boolean,
): PullRequests<One> {
  var all = (Array.isArray(items) ? items : []).filter(function (item) {
    return isRecord(item) && item.kind === "pr";
  });
  var toMerge = all
    .filter(function (item) {
      return !isFinishedPr(item);
    })
    .sort(byOrder);
  var finished = all
    .filter(function (item) {
      return isFinishedPr(item) && matches(item);
    })
    .sort(latestFirst)
    .map(function (item) {
      return { item: item, n: finishedMark(item) };
    });
  return { toMerge: numbered(toMerge, matches), finished: finished };
}

function commandBlocks(item: unknown): CommandBlock[] {
  var commands = record(item).commands;
  if (!Array.isArray(commands)) return [];
  return commands
    .filter(function (block: unknown): block is { label?: unknown; text: string } {
      return (
        isRecord(block) && typeof block.text === "string" && block.text !== ""
      );
    })
    .map(function (block) {
      return {
        label: typeof block.label === "string" ? block.label : "",
        text: block.text,
      };
    });
}

function shownBlocks(item: unknown): CommandBlock[] {
  var it: StoredItem = record(item);
  return isClosed(it) || isFinishedPr(it) ? [] : commandBlocks(it);
}

function options(item: unknown): AnswerOption[] {
  var list = record(item).options;
  if (!Array.isArray(list)) return [];
  return list.map(function (option: unknown) {
    return {
      label: str(record(option).label),
      detail: freeText(record(option).detail),
    };
  });
}

/* Whether the item still has this `option` at this place, as the user was shown it. */
function hasOption(
  item: unknown,
  index: number,
  option: AnswerOption,
): boolean {
  var now = options(item)[index];
  return !!now && now.label === option.label && now.detail === option.detail;
}

/* A copy control is its button id (`key`), what it copies (`text`), and what its button reads
   and is named while it is not the one copied last (`idle`; a null name leaves the button to be
   named by its text). */
function idControl(item: unknown): CopyControl {
  var id = str(record(item).id);
  return {
    key: "id-" + id,
    text: id,
    idle: {
      text: id,
      name: "Copy this item's id, to name it to its session",
    },
  };
}

function blockControls(item: unknown): BlockControl[] {
  var id = str(record(item).id);
  return shownBlocks(item).map(function (block, index) {
    return {
      key: "cmd-" + id + "-" + index,
      label: block.label,
      text: block.text,
      idle: {
        text: "Copy",
        name: block.label ? "Copy: " + block.label : "Copy command",
      },
    };
  });
}

function answerControl(item: unknown): CopyControl {
  var it: StoredItem = record(item);
  return {
    key: "cpa-" + str(it.id),
    text: str(record(it.user).answer),
    idle: { text: "Copy " + givenNoun(it), name: null },
  };
}

/* What the text the user gave on the item is called. */
function givenNoun(item: unknown): "reply" | "answer" {
  return record(item).kind === "report" ? "reply" : "answer";
}

/* What the control that closes the item beside what was given says it does, to a screen reader. */
function closeName(item: unknown): string {
  return record(item).kind === "report"
    ? "Close as read without sending the reply again"
    : "Close without answering";
}

/* `text` as one word of a shell command, quoted only when it holds more than a path needs. */
function shellWord(text: string): string {
  return /^[A-Za-z0-9\/._\-~+]+$/.test(text) ? text : "'" + text.replace(/'/g, "'\\''") + "'";
}

/* The command that marks an item done, run with the board's program `command`. */
function doneCommand(command: string, sid: string, itemId: string): string {
  return shellWord(command) + " done --session " + sid + " " + itemId + " '<what you did>'";
}

/* The item as a prompt for any agent, whether or not it knows this board: the last lines tell it
   how to hand the item back once it has done the task. `link` is the item's URL if it is safe to
   open, else null. */
function agentControl(
  item: unknown,
  context: { link: string | null; doneCommand: string },
): CopyControl {
  var it: StoredItem = record(item);
  var lines = [str(it.title)];
  if (it.why) lines.push("", str(it.why));
  if (it.unblocks) lines.push("Unblocks: " + str(it.unblocks));
  if (context.link) lines.push(context.link);
  shownBlocks(it).forEach(function (block, index) {
    lines.push("");
    if (index === 0) lines.push("Commands:");
    if (block.label) lines.push(block.label);
    lines.push(block.text);
  });
  lines.push(
    "",
    "This task is an item on agent-board. Once you have done it and checked that it worked, mark it done there, with one line on what you did:",
    context.doneCommand,
  );
  return {
    key: "copy-" + str(it.id),
    text: lines.join("\n"),
    idle: { text: "Copy for agent", name: null },
  };
}

function isCopied(copied: string | null, control: CopyControl): boolean {
  return copied === control.key;
}

function copyLabel(copied: string | null, control: CopyControl): ControlLabel {
  if (!isCopied(copied, control)) return control.idle;
  return { text: "Copied", name: control.idle.name && "Copied" };
}

var PULL_URL = /^https:\/\/github\.com\/([^\/]+\/[^\/]+)\/pull\/(\d+)/;

/* What names the pull request of an item: its repo and number, read from its address where the
   item does not name them, else empty. */
function pullRef(item: unknown): string {
  var it: StoredItem = record(item);
  var fromUrl = PULL_URL.exec(str(it.url)) || [];
  var repo = str(it.repo) || str(fromUrl[1]);
  var number = str(it.number || fromUrl[2]);
  return repo + (number ? "#" + number : "");
}

/* All that a search looks through in an item, in lower case. The page does not have the body of
   every report that was read, so none of those bodies is looked through. */
function searchText(item: unknown): string {
  var it: StoredItem = record(item);
  var parts = [
    it.title,
    it.why,
    it.unblocks,
    it.note,
    it.linkLabel,
    record(it.user).answer,
    it.id,
    pullRef(it),
  ];
  if (isOpenReport(it)) parts.push(it.body);
  commandBlocks(it).forEach(function (block) {
    parts.push(block.label, block.text);
  });
  (Array.isArray(it.runs) ? it.runs : []).forEach(function (run: unknown) {
    parts.push(record(run).label, record(run).stage);
  });
  return parts.map(str).join(" ").toLowerCase();
}

/* Whether every one of the `terms` of a search is in `text`; both are in lower case. */
function found(text: string, terms: string[]): boolean {
  return terms.every(function (term) {
    return text.indexOf(term) >= 0;
  });
}

function freeText(value: unknown): string {
  return str(value).trim();
}

/* What the server says of a typed delivery, in an item's `typed`. A value that is not here reads
   as none. */
var TYPED: Record<TypedState, Said> = {
  sending: { tone: "", text: "Sending." },
  delivered: { tone: "", text: "Delivered." },
  failed: { tone: "bad", text: "Could not deliver.", sendAgain: true },
  unconfirmed: { tone: "warn", text: "Sent, not confirmed.", sendAgain: true },
};

function typedState(item: StoredItem): TypedState | null {
  return Object.prototype.hasOwnProperty.call(TYPED, str(item.typed))
    ? (str(item.typed) as TypedState)
    : null;
}

function takesAnswer(item: StoredItem): boolean {
  return (
    item.kind === "action" ||
    item.kind === "decision" ||
    item.kind === "report"
  );
}

function isOpenReport(item: StoredItem): boolean {
  return item.kind === "report" && !isClosed(item);
}

/* The reports that the user has not read, also those with a reply on its way. */
function openReports<One extends StoredItem>(items: One[]): One[] {
  return items.filter(isOpenReport).sort(byOrderThenWaitingTime);
}

/* Names one writing of the report by its session. A body that was fetched under another one is
   not the report's body any more. */
function reportVersion(item: unknown): string {
  var it: StoredItem = record(item);
  return str(it.seq) || str(it.updatedAt);
}

function handedBack(item: StoredItem): boolean {
  var user = record(item.user);
  return item.kind === "decision" || item.kind === "report"
    ? !!str(user.answer)
    : !!user.done;
}

/* What a click that left an action's box `checked` asks of the server. The box can still show a
   tick the session has taken back by opening the item again, so of an `item` without a tick every
   click is a tick. */
function tick(item: unknown, checked: boolean): { done: boolean } {
  return { done: checked || !handedBack(record(item)) };
}

/* Whether the session has taken back the tick that the row of an action still shows: `drawn` is
   the item the row was built from, `item` the one the board has now. */
function tickTakenBack(drawn: unknown, item: unknown): boolean {
  var was: StoredItem = record(drawn);
  var now: StoredItem = record(item);
  return (
    was.kind === "action" &&
    handedBack(was) &&
    now.kind === "action" &&
    !isClosed(now) &&
    !handedBack(now)
  );
}

/* How far what the user gave on the open item got. Nothing can be typed into an ended session, so
   there its message is not offered to be sent again; the item offers that once the session is
   live. A resume does not by itself type a message that failed or was not confirmed, so the text
   says to send that one again. */
function waiting(
  item: StoredItem,
  session: Fields,
  typed: TypedState | null,
): Said {
  if (!item.pending) return { tone: "", text: "Claude has seen it." };
  var said = TYPED[typed || "sending"];
  if (!session.live)
    return {
      tone: "warn",
      text: said.sendAgain
        ? "The session has ended. Once it is resumed, send this again."
        : "The session has ended. Claude sees this only when it is resumed.",
    };
  return said;
}

/* What became of the user's answer on the item, or null when there is nothing to say of one:
   `typed` is the state of its typed delivery or null, `tone` and `text` are what is said,
   `trouble` whether that warns, and `sendAgain` whether the user may have it sent once more.
   Of a closed item only that its typed delivery arrived is said. */
function answerDelivery(item: unknown, session: unknown): Delivery | null {
  var it: StoredItem = record(item);
  if (!takesAnswer(it)) return null;
  var typed = typedState(it);
  if (isClosed(it) ? typed !== "delivered" : !handedBack(it)) return null;
  return deliveryOf(it, session);
}

/* What became of the request to deploy the item, in the shape of answerDelivery(), or null when
   the item is not one that waits for its hub to act on a request. */
function requestDelivery(item: unknown, session: unknown): Delivery | null {
  var it: StoredItem = record(item);
  if (it.kind !== "deploy" || it.deployState !== "requested" || isClosed(it))
    return null;
  return deliveryOf(it, session);
}

/* A closed item is given only with a typed state. */
function deliveryOf(item: StoredItem, session: unknown): Delivery {
  var typed = typedState(item);
  var said = isClosed(item)
    ? TYPED[typed as TypedState]
    : waiting(item, record(session), typed);
  return {
    typed: typed,
    tone: said.tone,
    text: said.text,
    trouble: said.tone !== "",
    sendAgain: !!said.sendAgain,
  };
}

/* Whether the user may close the item beside what became of the answer. `shown` is the
   answerDelivery() the row shows, or null while it shows the answer controls, which for a report
   have a button of their own to close it. */
function offersClose(item: unknown, shown: Delivery | null): boolean {
  var it: StoredItem = record(item);
  if (isClosed(it)) return false;
  if (it.kind === "report") return !!shown && shown.trouble;
  return it.kind === "decision" && (!shown || shown.trouble);
}

export {
  answerDelivery,
  requestDelivery,
  offersClose,
  openReports,
  reportVersion,
  commandBlocks,
  shownBlocks,
  options,
  hasOption,
  idControl,
  answerControl,
  givenNoun,
  closeName,
  handedBack,
  tick,
  tickTakenBack,
  blockControls,
  agentControl,
  doneCommand,
  isCopied,
  copyLabel,
  pullRef,
  searchText,
  found,
  freeText,
  isFinishedPr,
  pullRequests,
  byOrder,
  byOrderThenWaitingTime,
  byWaitingTime,
  finishedAt,
  numbered,
};
