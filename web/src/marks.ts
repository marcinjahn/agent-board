/* The classes and words of the state marks, the counts and the notices. An attribute that is
   undefined is left out. */

import type { DrawingName } from "./drawings.ts";
import type { View } from "./rules/page-layout.ts";
import type { ShownState, Trouble } from "./rules/session-state.ts";

export type SignTone = Trouble["tone"];

export function markClass(shown: { shape: string; tone: string }): string {
  return "mark mark-" + shown.shape + " " + shown.tone;
}

/* The mark of a state, as SessionState.shown() gives it. `worded` says that words beside it say
   the state, so a screen reader is not to hear the mark as well. */
export function markAttributes(
  shown: Pick<ShownState, "shape" | "tone" | "label">,
  worded?: boolean,
) {
  return {
    class: markClass(shown),
    role: worded ? undefined : ("img" as const),
    title: shown.label,
    "aria-label": worded ? undefined : shown.label,
    "aria-hidden": worded ? ("true" as const) : undefined,
  };
}

export const NEEDS_YOU = "Needs you";

function needsYouWords(count: number): string {
  return count + " need you";
}

/* The count of what needs the user. `state` is the state it stands for where no words beside it say
   that. */
export function countAttributes(count: number, state?: string) {
  const needs = needsYouWords(count);
  return {
    class: "count count-mark",
    role: "img" as const,
    title: state ?? NEEDS_YOU,
    "aria-label": state === undefined ? needs : state + ", " + needs,
  };
}

/* What stands beside the count of what needs the user: the state itself where it is that. */
export function needsWords(shown: Pick<ShownState, "state" | "label">): string {
  return shown.state === "waiting" ? shown.label : NEEDS_YOU;
}

/* The quiet number of the reports that wait to be read; "" for none. */
export function toReadWords(count: number): string {
  return count > 0 ? count + " to read" : "";
}

/* The buttons of the view switch, in their order. */
export const VIEW_BUTTONS: readonly { view: View; label: string }[] = [
  { view: "decisions", label: "Decisions" },
  { view: "control", label: "Control" },
];

export function viewButtonAttributes(view: View, current: View) {
  return {
    type: "button" as const,
    class: "btn view",
    id: "view-" + view,
    "aria-pressed": view === current ? ("true" as const) : ("false" as const),
  };
}

/* The count on a button of the view switch. */
export function viewCountAttributes(count: number) {
  return { class: "count", title: NEEDS_YOU, "aria-label": needsYouWords(count) };
}

export function troubleDrawing(tone: SignTone): DrawingName {
  return `trouble-${tone}`;
}

export function troubleAttributes(trouble: Trouble) {
  return {
    class: "trouble " + trouble.tone,
    role: "img" as const,
    title: trouble.text,
    "aria-label": trouble.text,
  };
}

/* A trouble sign beside words that say the trouble, so for the eye alone. */
export function signAttributes(tone: SignTone) {
  return { class: "trouble " + tone, "aria-hidden": "true" as const };
}

export function noticeClass(tone: SignTone): string {
  return tone === "bad" ? "note bad" : "note";
}
