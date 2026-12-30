/* What an item that is open by itself says it is, and which buttons it has. */

import type { Item } from "../payloads.ts";
import { itemDeploy } from "./deploys.ts";
import type { Delivery } from "./item-rules.ts";
import * as ItemRules from "./item-rules.ts";
import { isOpen, str } from "./notification-rules.ts";

const KINDS: Partial<Record<string, string>> = {
  decision: "Decision",
  action: "Action",
  report: "Report",
  pr: "Pull request",
  waiting: "Waiting",
};

export function kindWords(item: Item): string {
  return KINDS[str(item.kind)] ?? "Item";
}

export type ItemButton =
  | "save-answer"
  | "send-reply"
  | "leave-reply"
  | "got-it"
  | "reply"
  | "mark-done"
  | "take-back-tick"
  | "copy-for-agent"
  | "change-answer"
  | "copy-answer"
  | "send-again"
  | "close"
  | "copy-typed"
  | "deploy";

export type ItemShown = {
  item: Item;
  delivery: Delivery | null;
  editing: boolean;
  close: boolean;
  /** The board has the item no more. */
  gone: boolean;
};

/* The buttons at the foot, from the main one on. */
export function buttonsOf(shown: ItemShown): ItemButton[] {
  const { item, delivery } = shown;
  if (shown.gone) return ["copy-typed"];
  const sendAgain: ItemButton[] = delivery?.sendAgain ? ["send-again"] : [];
  const close: ItemButton[] = shown.close ? ["close"] : [];
  if (!isOpen(item)) return [...sendAgain, ...copyAnswer(item)];
  if (item.kind === "action")
    return ItemRules.handedBack(item)
      ? [...sendAgain, "take-back-tick"]
      : ["mark-done", "copy-for-agent"];
  if (itemDeploy(item)?.can) return ["deploy", ...sendAgain];
  if (item.kind !== "decision" && item.kind !== "report") return sendAgain;
  if (delivery)
    return [...sendAgain, "change-answer", ...copyAnswer(item), ...close];
  if (item.kind === "decision") return ["save-answer", ...close];
  return shown.editing
    ? ["send-reply", "leave-reply", "got-it"]
    : ["got-it", "reply"];
}

export function givenBy(item: Item): Record<string, unknown> {
  return item.user && typeof item.user === "object" ? { ...item.user } : {};
}

/* How a finished item ended, and when that was; an answer tells its own time. */
export function endingOf(item: Item): { words: string; at: string } {
  const { answer, at } = givenBy(item);
  const answered = !!ItemRules.freeText(answer);
  return {
    words: endingWords(item, answered),
    at: (answered && str(at)) || str(item.resolvedAt),
  };
}

function endingWords(item: Item, answered: boolean): string {
  if (item.status === "dropped") return "Dropped";
  if (item.kind === "report") return answered ? "Replied" : "Read";
  if (item.kind === "decision")
    return answered ? "Answered" : "Closed without an answer";
  return "Done";
}

function copyAnswer(item: Item): ItemButton[] {
  const takesText = item.kind === "decision" || item.kind === "report";
  return takesText && ItemRules.handedBack(item) ? ["copy-answer"] : [];
}

/* Whether the item has the field for an answer or a reply. */
export function hasAnswerField(
  shown: Pick<ItemShown, "item" | "delivery" | "editing">,
): boolean {
  const { item, delivery, editing } = shown;
  if (!isOpen(item) || delivery) return false;
  return item.kind === "decision" || (item.kind === "report" && editing);
}
