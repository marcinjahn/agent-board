/* The drawings of the page, as data. */

/* The data of a stroked path, or that and the class that draws it otherwise. */
type Part = string | readonly [path: string, className: string];

/* The other arrows are this one turned about the middle of the grid. */
const ARROW_LEFT = "M13.5 8h-11M7 3.5L2.5 8 7 12.5";

/* On a 16 by 16 grid. */
const DRAWINGS = {
  /* The marks of states. */
  minus: ["M2.5 8a5.5 5.5 0 1 0 11 0a5.5 5.5 0 1 0-11 0z", "M5.5 8h5"],
  dotted: [["M2.5 8a5.5 5.5 0 1 0 11 0a5.5 5.5 0 1 0-11 0z", "dotted"]],
  disc: [["M3 8a5 5 0 1 0 10 0a5 5 0 1 0-10 0z", "solid"]],
  check: ["M2.5 8.5l3.5 3.5 7.5-8"],
  cross: ["M3.5 3.5l9 9M12.5 3.5l-9 9"],
  chevron: ["M5 2.5L11 8l-6 5.5"],
  /* As wide as the disc with its edge, for the marks at the start of a row. */
  block: [
    [
      "M5 3.5h6a1.5 1.5 0 0 1 1.5 1.5v6a1.5 1.5 0 0 1-1.5 1.5H5a1.5 1.5 0 0 1-1.5-1.5V5a1.5 1.5 0 0 1 1.5-1.5z",
      "edged",
    ],
  ],
  "small-ring": ["M4 8a4 4 0 1 0 8 0a4 4 0 1 0-8 0z"],
  pause: ["M5.5 3.5v9M10.5 3.5v9"],
  /* The trouble signs, by their tone. */
  "trouble-bad": [
    ["M8 1.5l7 12.5H1z", "solid"],
    ["M8 6.5v3", "knockout"],
    ["M8 11.6v.8", "knockout"],
  ],
  "trouble-warn": [
    "M8 2.5l6 10.5H2z",
    "M8 6.5v2.5",
    ["M7.1 11.2a.9.9 0 1 0 1.8 0a.9.9 0 1 0-1.8 0z", "solid"],
  ],
  /* The kinds of items. */
  question: ["M5.5 6a2.5 2.5 0 1 1 3.6 2.2c-.7.4-1.1.8-1.1 1.8", "M8 12.4v.8"],
  report: ["M3.5 2h9v12h-9z", "M6 5.5h4M6 8h4M6 10.5h2.5"],
  "pull-request": [
    "M2.5 4a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0z",
    "M2.5 12a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0z",
    "M10.5 12a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0z",
    "M4 5.5v5M12 10.5V5.5a1.5 1.5 0 0 0-1.5-1.5H8M9.5 2.5L8 4l1.5 1.5",
  ],
  clock: ["M2.5 8a5.5 5.5 0 1 0 11 0a5.5 5.5 0 1 0-11 0z", "M8 5v3l2 1.5"],
  /* The icons of controls. */
  plus: ["M8 3v10M3 8h10"],
  fold: ["M6 4l4 4-4 4"],
  "chevron-down": ["M4 6l4 4 4-4"],
  /* A speech bubble */
  message: ["M2.5 3h11v8H8l-3 2.5V11H2.5z"],
  back: [ARROW_LEFT],
  "arrow-left": [ARROW_LEFT],
  "arrow-up": ["M8 13.5v-11M3.5 7L8 2.5 12.5 7"],
  "arrow-down": ["M8 2.5v11M12.5 9L8 13.5 3.5 9"],
  "arrow-right": ["M2.5 8h11M9 12.5L13.5 8 9 3.5"],
  copy: ["M5.5 5.5h8v8h-8z", "M3.5 10.5h-1v-8h8v1"],
  close: ["M4 4l8 8M12 4l-8 8"],
  folder: ["M2 4h4l1.5 1.5H14V12.5H2z"],
  "terminal-open": ["M1.5 2.5h13v11h-13z", "M9.5 2.5v11M7 6L4.5 8 7 10"],
  "terminal-close": ["M1.5 2.5h13v11h-13z", ["M9 2.5h5.5v11H9z", "solid"]],
  "sessions-open": ["M1.5 2.5h13v11h-13z", "M6.5 2.5v11M9 6l2.5 2L9 10"],
  "sessions-close": ["M1.5 2.5h13v11h-13z", ["M1.5 2.5H7v11H1.5z", "solid"]],
  ring: ["M2.5 8a5.5 5.5 0 1 0 11 0a5.5 5.5 0 1 0-11 0z"],
  image: [
    "M2 3h12v10H2z",
    "M4.5 6.5a1 1 0 1 0 2 0a1 1 0 1 0-2 0z",
    "M2.5 11.5l3.5-3 2.5 2 2-1.5 3 2.5",
  ],
  /* Two sliders */
  settings: [
    "M2 5h7M12 5h2M2 11h2M7 11h7",
    "M9 5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0z",
    "M4 11a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0z",
  ],
  more: [
    ["M1.7 8a1.3 1.3 0 1 0 2.6 0a1.3 1.3 0 1 0-2.6 0z", "solid"],
    ["M6.7 8a1.3 1.3 0 1 0 2.6 0a1.3 1.3 0 1 0-2.6 0z", "solid"],
    ["M11.7 8a1.3 1.3 0 1 0 2.6 0a1.3 1.3 0 1 0-2.6 0z", "solid"],
  ],
  /* Rows with a box each */
  items: ["M2 3h3v3H2zM2 10h3v3H2z", "M8 4.5h6M8 11.5h6"],
  /* A flag to reach */
  initiative: ["M3.5 14.5V2", "M3.5 2.5h9l-2.5 3 2.5 3h-9"],
  /* What goes up and out */
  deploys: ["M8 10.5v-8M4.5 6L8 2.5 11.5 6", "M2.5 9.5v4h11v-4"],
  "bell-off": [
    "M4.5 11V7a3.5 3.5 0 0 1 7 0v4l1 1h-9z",
    "M7 14h2",
    "M2.5 2.5l11 11",
  ],
  /* A window with a prompt */
  terminal: ["M1.5 2.5h13v11h-13z", "M4.5 6l2 2-2 2M8.5 10.5h3"],
} satisfies Record<string, readonly Part[]>;

export type DrawingName = keyof typeof DRAWINGS;

/* What the `svg` of an icon carries: it is for the eye alone, so what holds it says what it
   means. */
export const ICON_ATTRIBUTES = {
  class: "icon",
  viewBox: "0 0 16 16",
  "aria-hidden": "true",
  focusable: "false",
} as const;

export function pathsOf(
  name: DrawingName,
): { d: string; className?: string }[] {
  const parts: readonly Part[] = DRAWINGS[name];
  return parts.map((part) =>
    typeof part === "string" ? { d: part } : { d: part[0], className: part[1] },
  );
}
