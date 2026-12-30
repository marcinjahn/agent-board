/* What the second line of an item's row says, and the words for the state of a pull request. An item
   is whatever a stored board holds, so no field is taken to be well formed. */

import { isReadReport } from "./item-groups.ts";
import * as ItemRules from "./item-rules.ts";
import type { Delivery, StoredItem } from "./item-rules.ts";
import type { LinePart } from "./line-parts.ts";
import * as MirroredItems from "./mirrored-items.ts";
import * as NotificationRules from "./notification-rules.ts";
import { instant } from "./time-ago.ts";

export type RowLine = {
  /** Names the pull request that the row is of, else empty. It stands before the parts. */
  ref: string;
  parts: LinePart[];
};

type Words = [tone: string, text: string];

const { str } = NotificationRules;

/* In characters. A free text that is longer is left out of the row, never cut. */
const LONGEST_GIVEN = 40;
const LONGEST_REASON = 80;

/* Only a capital after it shows that a full stop ended the sentence and not an abbreviation. */
const FIRST_SENTENCE = /^.*?[.!?…]["”')]*(?=\s["“'(]*\p{Lu})/u;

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

export function isPullStateKnown(prState: unknown): boolean {
  return str(prState) !== "";
}

/* Null where nothing is known of the checks. */
export function checksWords(checks: unknown): Words | null {
  return CHECKS[str(checks)] ?? null;
}

function counted(count: number, one: string, more: string): string {
  return count + " " + (count === 1 ? one : more);
}

/* A part for each of the `texts` that says something. */
function textParts(...texts: (string | null | undefined)[]): LinePart[] {
  return texts.flatMap((text) => (text ? [{ text }] : []));
}

function fits(text: string, longest: number): boolean {
  return [...text].length <= longest;
}

function onOneLine(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

function plainWords(markdown: unknown): string {
  return onOneLine(
    str(markdown)
      .replace(/^\s*(?:```.*|#{1,6}\s+|>\s?|[-*+]\s+|\d+\.\s+)/gm, "")
      .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
      .replace(/\*\*|__|`/g, ""),
  );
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

function asks(item: StoredItem): LinePart[] {
  if (item.kind === "decision") return [{ text: answers(item) }];
  if (item.kind === "action") return [{ text: commands(item) }];
  if (item.kind === "report")
    return [{ text: "came", at: str(item.createdAt) || str(item.updatedAt) }];
  return [];
}

function reason(item: StoredItem): LinePart[] {
  const whole = plainWords(item.why) || plainWords(item.note);
  const said = [whole, FIRST_SENTENCE.exec(whole)?.[0]].find(
    (text) => text && fits(text, LONGEST_REASON),
  );
  return [
    said ? { text: said } : { text: "Waiting", since: str(item.createdAt) },
  ];
}

/* What the user gave on the item, if it has room beside what became of it. */
function given(item: StoredItem, delivery: Delivery | null): LinePart[] {
  const quoted = "“" + answerOf(item) + "”";
  return fits(quoted + (delivery?.text ?? ""), LONGEST_GIVEN)
    ? [{ text: quoted }]
    : [];
}

function answerOf(item: StoredItem): string {
  const user = item.user as { answer?: unknown } | null | undefined;
  return onOneLine(str(user?.answer));
}

/* Of a report among the read ones, whose section says what it is. */
function readReportParts(
  item: StoredItem,
  delivery: Delivery | null,
): LinePart[] {
  const closedAt = str(item.resolvedAt);
  const after = textParts(delivery?.text);
  if (item.status === "dropped")
    return [{ text: "dropped", clockAt: closedAt }, ...after];
  if (!answerOf(item)) return [{ text: "read", clockAt: closedAt }, ...after];
  const user = item.user as { at?: unknown } | null | undefined;
  const repliedAt = NotificationRules.isOpen(item) ? str(user?.at) : closedAt;
  return [
    { text: "replied", clockAt: repliedAt },
    ...given(item, delivery),
    ...after,
  ];
}

function ending(item: StoredItem, delivery: Delivery | null): LinePart[] {
  const at = str(item.resolvedAt);
  if (item.status === "dropped") return [{ text: "dropped", at }];
  const answered = !!answerOf(item);
  if (item.kind !== "decision") return [{ text: "done", at }];
  if (answered) return [{ text: "answered", at }, ...given(item, delivery)];
  /* The first part already says that it is closed, so the second one is there for its time alone. */
  return [
    { text: "closed without an answer" },
    ...(instant(at) === null ? [] : [{ text: "closed", at }]),
  ];
}

function pullLine(item: StoredItem): RowLine {
  const finished = ItemRules.isFinishedPr(item);
  const checks = finished ? null : checksWords(item.checks);
  return {
    ref: ItemRules.pullRef(item),
    parts: textParts(pullStateWords(item.prState)[1], checks?.[1]),
  };
}

function itemParts(
  item: StoredItem,
  delivery: Delivery | null,
  askedAgain: boolean,
): LinePart[] {
  if (isReadReport(item, delivery)) return readReportParts(item, delivery);
  const kind = KIND_WORDS[str(item.kind)];
  if (!NotificationRules.isOpen(item))
    return [
      ...textParts(kind),
      ...ending(item, delivery),
      ...textParts(delivery?.text),
    ];
  if (item.kind === "waiting") return reason(item);
  if (delivery) return textParts(kind, delivery.text);
  return [...textParts(kind, askedAgain ? "asked again" : null), ...asks(item)];
}

/* `delivery` is what became of what the user gave on the item, if there is anything to say of it.
   `askedAgain`: the session has taken back what the user gave. */
export function itemLine(
  item: StoredItem,
  delivery: Delivery | null,
  askedAgain: boolean,
): RowLine {
  if (item.kind === "pr") return pullLine(item);
  return { ref: "", parts: itemParts(item, delivery, askedAgain) };
}

/* Of a dialog of the session's terminal. */
export function dialogLine(dialog: unknown): RowLine {
  const { subagent, ending: ended } = MirroredItems.lines(dialog);
  return {
    ref: "",
    parts: ended.length
      ? textParts(...ended)
      : textParts("Waits in the terminal", subagent),
  };
}
