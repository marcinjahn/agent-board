/* The elements that no component owns. */
export const HANDED_OVER = [] as const;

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
  "--form-top",
] as const;
