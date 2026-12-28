/* What the frame writes on `.wrap`, the element the page is mounted in: how the page is arranged,
   by which the style sheets lay it out, and the measures they take from the script. */

import { cssValue } from "./css-values.ts";
import type { Arrangement, ShownViews } from "./rules/page-layout.ts";
import * as LayoutStore from "./stores/layout.ts";

/* The attributes, classes and style properties of `.wrap` that only this module reads and writes. */
export const FRAME_ATTRIBUTES = [
  "data-arrangement",
  "data-view",
  "data-rail",
  "data-sessions-open",
  "compact",
  "squeezed",
  "short-upright",
  "dragging-handle",
  "--sessions-width",
  "--main-width",
  "--bar-height",
  "--form-top",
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
  wrap().toggleAttribute("data-rail", shown.rail);
}

/* Whether the page is drawn as `arrangement`. The layout store can be ahead of what is drawn. */
export function drawnAs(arrangement: Arrangement): boolean {
  return wrap().getAttribute("data-arrangement") === arrangement;
}

/* Whether the bar heads the page and the sessions are a page it opens; otherwise they are a list at
   the side. */
export function barStands(): boolean {
  return drawnAs("phone");
}

export function writeSessionsOpen(open: boolean): void {
  wrap().toggleAttribute("data-sessions-open", open);
}

/* Puts on the page what the layout store says of the compact view and of the room it has. */
export function writeCompactView(): void {
  const compact = LayoutStore.compact.value;
  wrap().classList.toggle("compact", compact);
  document.documentElement.classList.toggle("compact", compact);
  wrap().classList.toggle("squeezed", compact && LayoutStore.squeezed.value);
  wrap().classList.toggle("short-upright", LayoutStore.shortUpright.value);
}

/* The compact view begins below the bar. */
export function writeBarHeight(height: number): void {
  writeProperty("--bar-height", `${height}px`);
}

/* The upper edge of the start form that is open over the page; null where the style sheet says it. */
export function writeFormTop(top: number | null): void {
  if (top === null) wrap().style.removeProperty("--form-top");
  else writeProperty("--form-top", `${top}px`);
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
