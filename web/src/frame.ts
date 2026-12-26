/* What the frame writes on `.wrap`, the element the page is mounted in: how the page is arranged,
   by which the style sheets lay it out, and the widths of the columns. */

import { cssValue } from "./css-values.ts";
import type { Arrangement, ShownViews } from "./rules/page-layout.ts";

function wrap(): HTMLElement {
  const element = document.querySelector<HTMLElement>(".wrap");
  if (!element) throw new Error("index.html has no .wrap");
  return element;
}

export function writeArrangement(arrangement: Arrangement, shown: ShownViews): void {
  writeAttribute("data-arrangement", arrangement);
  writeAttribute(
    "data-view",
    !shown.control ? "decisions" : shown.decisions ? "both" : "control",
  );
  wrap().toggleAttribute("data-rail", shown.rail);
}

/* Whether the page is drawn as `arrangement`. The layout store can be ahead of what is drawn. */
export function drawnAs(arrangement: Arrangement): boolean {
  return wrap().getAttribute("data-arrangement") === arrangement;
}

/* Null where a column has no width of its own. */
export function writeColumnWidths(sessions: number | null, decisions: number | null): void {
  writeWidth("--sessions-width", sessions);
  writeWidth("--main-width", decisions);
}

export function markDragging(on: boolean): void {
  wrap().classList.toggle("dragging-handle", on);
}

function writeAttribute(name: string, value: string): void {
  if (wrap().getAttribute(name) !== value) wrap().setAttribute(name, value);
}

/* The style sheet's own width holds while `width` is that or null. */
function writeWidth(name: string, width: number | null): void {
  const { style } = wrap();
  const value = `${width}px`;
  if (width === null || width === parseFloat(cssValue(name))) style.removeProperty(name);
  else if (style.getPropertyValue(name) !== value) style.setProperty(name, value);
}
