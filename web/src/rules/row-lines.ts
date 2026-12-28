/* What the second line of an item's row says, and the words for the state of a pull request. An item
   is whatever a stored board holds, so no field is taken to be well formed. */

import * as ItemRules from "./item-rules.ts";
import type { Delivery, StoredItem } from "./item-rules.ts";
import * as MirroredItems from "./mirrored-items.ts";
import * as NotificationRules from "./notification-rules.ts";

export type RowLine = {
  /** Names the pull request that the row is of, else empty. */
  ref: string;
  text: string;
};

type Words = [tone: string, text: string];

const { str } = NotificationRules;

/* More than any row has room for. */
const LONGEST = 200;

const KIND_WORDS: Partial<Record<string, string>> = {
  decision: "Decision",
  action: "Action",
  report: "Report",
  waiting: "Waiting",
};

const PR_STATE: Partial<Record<string, Words>> = {
  draft: ["", "Draft"],
  open: ["accent", "Open"],
  approved: ["ok", "Approved"],
  changes_requested: ["bad", "Changes requested"],
  merged: ["merged", "Merged"],
  closed: ["bad", "Closed"],
};

const CHECKS: Partial<Record<string, Words>> = {
  passing: ["ok", "Checks passing"],
  failing: ["bad", "Checks failing"],
  running: ["accent", "Checks running"],
};

export function pullStateWords(prState: unknown): Words {
  return PR_STATE[str(prState)] ?? ["", str(prState) || "Unknown"];
}

/* Null where nothing is known of the checks. */
export function checksWords(checks: unknown): Words | null {
  return CHECKS[str(checks)] ?? null;
}

function counted(count: number, one: string, more: string): string {
  return count + " " + (count === 1 ? one : more);
}

function joined(parts: (string | null | undefined)[]): string {
  return parts.filter(Boolean).join(" · ");
}

/* The first words of a Markdown text as plain ones. */
function firstWords(markdown: unknown): string {
  return str(markdown)
    .slice(0, 2 * LONGEST)
    .replace(/^\s*(?:```.*|#{1,6}\s+|>\s?|[-*+]\s+|\d+\.\s+)/gm, "")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\*\*|__|`/g, "")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, LONGEST);
}

function answers(item: StoredItem): string {
  const labels = ItemRules.options(item)
    .map(({ label }) => label)
    .filter(Boolean);
  if (!labels.length) return "answer in your own words";
  const recommended = labels.includes(str(item.recommended));
  return (
    counted(labels.length, "answer", "answers") +
    (recommended ? ", one recommended" : "")
  );
}

function commands(item: StoredItem): string {
  const count = ItemRules.shownBlocks(item).length;
  return count
    ? counted(count, "command", "commands") + " to run"
    : "nothing to run";
}

function asks(item: StoredItem): string {
  if (item.kind === "decision") return answers(item);
  if (item.kind === "action") return commands(item);
  return firstWords(item.body);
}

function ending(item: StoredItem): string {
  const given = (item.user as { answer?: unknown } | null | undefined)?.answer;
  const answer = ItemRules.freeText(given).replace(/\s+/g, " ");
  if (item.kind === "report")
    return answer ? "replied “" + answer + "”" : "read";
  if (item.status === "dropped") return "dropped";
  if (item.kind === "decision")
    return answer ? "answered “" + answer + "”" : "closed without an answer";
  return "done";
}

function pullLine(item: StoredItem): RowLine {
  const finished = ItemRules.isFinishedPr(item);
  const checks = finished ? null : checksWords(item.checks);
  return {
    ref: ItemRules.pullRef(item),
    text: joined([pullStateWords(item.prState)[1], checks?.[1]]),
  };
}

/* `delivery` is what became of what the user gave on the item, if there is anything to say of it.
   `askedAgain`: the session has taken back what the user gave. */
export function itemLine(
  item: StoredItem,
  delivery: Delivery | null,
  askedAgain: boolean,
): RowLine {
  if (item.kind === "pr") return pullLine(item);
  const kind = KIND_WORDS[str(item.kind)];
  if (!NotificationRules.isOpen(item))
    return { ref: "", text: joined([kind, ending(item), delivery?.text]) };
  if (item.kind === "waiting")
    return { ref: "", text: firstWords(item.why) || firstWords(item.note) };
  return {
    ref: "",
    text: joined([
      kind,
      askedAgain && !delivery ? "asked again" : null,
      delivery ? delivery.text : asks(item),
    ]),
  };
}

/* Of a dialog of the session's terminal. */
export function dialogLine(dialog: unknown): RowLine {
  const { subagent, ending: ended } = MirroredItems.lines(dialog);
  return {
    ref: "",
    text: joined(ended.length ? ended : ["Waits in the terminal", subagent]),
  };
}
