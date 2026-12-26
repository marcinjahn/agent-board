import { Component, createElement } from "preact";
import type { ComponentChildren, HTMLAttributes } from "preact";

/* The elements whose content and attributes `board.js` writes, each with all that is in it. */
export const HANDED_OVER = [
  "notify",
  "reach",
  "phone-panel",
  "reach-warnings",
  "start-panel",
  "app",
  "control",
  "control-bar",
] as const;

/* The elements that `board.js` makes, empty, and removes for a component to render into, by
   selector. */
export const MOUNT_POINTS = [".blank"] as const;

/* The elements of which `board.js` writes only the attributes, by selector. A component draws what
   is in them and gives them attributes that never change. */
export const ATTRIBUTES_HANDED_OVER = [".wrap"] as const;

/* The attributes, classes and style properties of `.wrap` that only `frame.ts` reads and writes. */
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
] as const;

type Props = Omit<HTMLAttributes<HTMLElement>, "id"> & {
  as: "div" | "p" | "section" | "main";
  id: (typeof HANDED_OVER)[number];
  children?: ComponentChildren;
};

/* Renders the element once and never again, so a redraw leaves what `board.js` made of it. */
export class HandedOver extends Component<Props> {
  override shouldComponentUpdate(): boolean {
    return false;
  }

  override render({ as, children, ...attributes }: Props) {
    return createElement(as, attributes, children);
  }
}
