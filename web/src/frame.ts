/* What the frame writes on `.wrap`, the element the page is mounted in: how the page is arranged,
   by which the style sheets lay it out, and the measures they take from the script. */

import { cssValue } from "./css-values.ts";
import * as PageLayout from "./rules/page-layout.ts";
import type {
  Arrangement,
  KeyboardUse,
  ShownViews,
} from "./rules/page-layout.ts";
import * as LayoutStore from "./stores/layout.ts";

/* The attributes, classes and style properties of `.wrap` that only this module reads and writes. */
export const FRAME_ATTRIBUTES = [
  "data-arrangement",
  "data-view",
  "data-rails",
  "data-arriving",
  "data-keyboard",
  "compact",
  "squeezed",
  "low-panes",
  "short-upright",
  "dragging-handle",
  "--sessions-width",
  "--main-width",
  "--bar-height",
  "--foot-height",
] as const;

function wrap(): HTMLElement {
  const element = document.querySelector<HTMLElement>(".wrap");
  if (!element) throw new Error("index.html has no .wrap");
  return element;
}

export function writeArrangement(
  arrangement: Arrangement,
  shown: ShownViews,
): void {
  writeAttribute("data-arrangement", arrangement);
  writeAttribute(
    "data-view",
    !shown.control ? "overview" : shown.overview ? "both" : "control",
  );
  const rails = [
    ...(shown.sessionsRail ? ["sessions"] : []),
    ...(shown.controlRail ? ["control"] : []),
  ];
  if (rails.length) writeAttribute("data-rails", rails.join(" "));
  else wrap().removeAttribute("data-rails");
}

/* What a move of the reader's own has just brought into sight. */
export type Arrival =
  "session" | "list" | "place" | "sessions-pane" | "control-pane";

let latestArrival = 0;

/* Has the style sheet fade in what `arrival` brought, to be called once that is on the page. It is
   said only while the fade runs, so that nothing replays it. */
export function markArrival(arrival: Arrival): void {
  const element = wrap();
  const said = element.getAttribute("data-arriving")?.split(" ") ?? [];
  element.setAttribute(
    "data-arriving",
    [...new Set([...said, arrival])].join(" "),
  );
  const fades = element
    .getAnimations({ subtree: true })
    .filter(
      (animation) =>
        animation instanceof CSSAnimation &&
        animation.animationName === "content-arrives",
    );
  const call = ++latestArrival;
  void Promise.allSettled(fades.map(({ finished }) => finished)).then(() => {
    if (call === latestArrival) element.removeAttribute("data-arriving");
  });
}

/* Whether the page is drawn as `arrangement`. The layout store can be ahead of what is drawn. */
export function drawnAs(arrangement: Arrangement): boolean {
  return wrap().getAttribute("data-arrangement") === arrangement;
}

/* Whether the bar heads the page and the sessions list is a page above the sessions; otherwise it
   stands beside them. */
export function barStands(): boolean {
  return drawnAs("phone");
}

/* Where the frame stands in the window. */
export function frameBox(): DOMRect {
  return wrap().getBoundingClientRect();
}

/* Null while the on-screen keyboard is closed. */
export function writeKeyboardUse(use: KeyboardUse | null): void {
  if (use) writeAttribute("data-keyboard", use);
  else wrap().removeAttribute("data-keyboard");
}

/* Puts on the page what the layout store says of the compact view, and of the room that it or the
   panes of a touch screen have. */
export function writeCompactView(): void {
  const compact = LayoutStore.compact.value;
  const panes = PageLayout.touchPanes({
    arrangement: LayoutStore.arrangement.value,
    finePointer: LayoutStore.fine.value,
  });
  wrap().classList.toggle("compact", compact);
  wrap().classList.toggle("squeezed", compact && LayoutStore.squeezed.value);
  wrap().classList.toggle("low-panes", panes && LayoutStore.low.value);
  wrap().classList.toggle("short-upright", LayoutStore.shortUpright.value);
}

/* The compact view and what covers the pane begin below the bar. */
export function writeBarHeight(height: number): void {
  writeProperty("--bar-height", `${height}px`);
}

/* The room that the Overview's end keeps for its foot, which on a phone holds the room of the bar of
   the places. */
export function writeFootHeight(height: number): void {
  writeProperty("--foot-height", `${height}px`);
}

export function writtenFootHeight(): number {
  return parseFloat(wrap().style.getPropertyValue("--foot-height")) || 0;
}

/* Null where a column has no width of its own. */
export function writeColumnWidths(
  sessions: number | null,
  overview: number | null,
): void {
  writeWidth("--sessions-width", sessions);
  writeWidth("--main-width", overview);
}

export function markDragging(on: boolean): void {
  wrap().classList.toggle("dragging-handle", on);
}

function writeAttribute(name: string, value: string): void {
  if (wrap().getAttribute(name) !== value) wrap().setAttribute(name, value);
}

/* The style sheet's own width holds while `width` is that or null. */
function writeWidth(name: string, width: number | null): void {
  if (width === null || width === parseFloat(cssValue(name)))
    wrap().style.removeProperty(name);
  else writeProperty(name, `${width}px`);
}

function writeProperty(name: string, value: string): void {
  const { style } = wrap();
  if (style.getPropertyValue(name) !== value) style.setProperty(name, value);
}
