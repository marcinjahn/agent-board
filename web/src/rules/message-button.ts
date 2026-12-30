/* What the message button beside the bar of the places shows and does. */

import { isLeftToUser } from "./sent-messages.ts";
import type { SentMessage } from "./sent-messages.ts";

/** What the button finds where the user is. */
export type MessageTarget =
  /** Control, whose message row has a field of its own. */
  | { where: "control"; field: "there" | "absent" | "disabled" }
  | { where: "overview"; form: "box"; ending: boolean }
  /** A session that takes no messages here, and the line that says why. */
  | { where: "overview"; form: "line"; text: string }
  | { where: "overview"; form: "none" }
  /** No session that a message could go to. */
  | { where: "nowhere" };

export type MessageButtonFacts = {
  target: MessageTarget;
  hasDraft: boolean;
  /** The messages to the session that are not known to have arrived. */
  undelivered: Pick<SentMessage, "state">[];
};

export type MessageButtonLook = {
  /** Opens the message box, puts the focus into Control's field, or does nothing. */
  press: "open" | "focus" | "none";
  isDimmed: boolean;
  name: string;
  /** `bad` and `warn`: a message whose end is left to the user. */
  mark: "draft" | "warn" | "bad" | null;
};

export const NAME = "Message to the session";

export function messageButton(facts: MessageButtonFacts): MessageButtonLook {
  const { target, hasDraft } = facts;
  const press = pressOf(facts);
  const takesText =
    press !== "none" && !(target.where === "overview" && target.form !== "box");
  const showsDraft = takesText && target.where === "overview" && hasDraft;
  const left = leftToUser(facts.undelivered);
  return {
    press,
    isDimmed: !takesText,
    name:
      left?.name ??
      (showsDraft ? NAME + ", a draft waits" : plainName(target, press)),
    mark: left?.mark ?? (showsDraft ? "draft" : null),
  };
}

function pressOf({
  target,
  undelivered,
}: MessageButtonFacts): MessageButtonLook["press"] {
  if (target.where === "nowhere") return "none";
  if (target.where === "control")
    return target.field === "there" ? "focus" : "none";
  if (target.form === "box") return target.ending ? "none" : "open";
  return target.form === "line" || undelivered.length > 0 ? "open" : "none";
}

function plainName(
  target: MessageTarget,
  press: MessageButtonLook["press"],
): string {
  if (press === "none") return NAME + ", not available";
  if (target.where === "overview" && target.form === "line")
    return "Messages: " + target.text;
  return NAME;
}

function leftToUser(
  undelivered: MessageButtonFacts["undelivered"],
): { mark: "warn" | "bad"; name: string } | null {
  const left = undelivered.filter(isLeftToUser);
  if (left.length === 0) return null;
  return left.some(({ state }) => state === "failed")
    ? { mark: "bad", name: NAME + ", a message was not delivered" }
    : { mark: "warn", name: NAME + ", a message is not confirmed" };
}
