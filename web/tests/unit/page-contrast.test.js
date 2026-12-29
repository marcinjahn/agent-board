/* That what the page writes and draws can be told from what it stands on, in every theme. Which
   ground lies under a text follows from how the page is nested, which no style sheet says: the pairs
   are a table here, tied to the rules that set their colours. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

import { STYLES } from "./page-files.js";
import { declarations, ruleOf, withoutComments } from "./style-rules.js";

const LEAST_FOR_TEXT = 4.5;
const LEAST_FOR_MARKS = 3;

/* A rule that writes or draws in each ink. */
const INKS = {
  ink: "body",
  "ink-2": ".hint",
  "ink-3": ".caption",
  accent: "a",
  "accent-ink": ".btn.primary",
  danger: ".btn.danger",
  "past-ink":
    ".custom-view .list.grouped-rows > li.past ~ li :is(.title, .hint:not(.warn, .bad))",
  "past-link": ".custom-view .list.grouped-rows > li.past ~ li .ref a",
  "needs-ink": ".count",
  "needs-edge": ".sheet-kind.waits",
  "mark-idle": ".mark",
  "mark-good": ".chip.ok",
  "mark-warn": ".hint.warn",
  "mark-bad": ".hint.bad",
  "mark-turn": ".chip.merged, .chip.turn",
};

/* The marks that are an edge or a filled shape, each with a rule that draws it. */
const SHAPES = {
  edge: ".field",
  "figure-edge": ".meter",
  "needs-edge": ".grouped-mark.needs .edged",
  "ink-3": ".switch.drawn::before",
  "accent-ink": ".switch.drawn:checked::before",
};

/* The marks of a list's row whose ink is no ink of a text there. */
const ROW_MARKS = [
  "needs-edge",
  "accent",
  "mark-good",
  "mark-warn",
  "mark-idle",
  "edge",
];

const STATE_MARKS = [
  "mark-idle",
  "mark-good",
  "mark-warn",
  "mark-bad",
  "mark-turn",
];

/* Every ground with a rule that sets it, the inks of the text on it, and those of the marks on it
   that are no ink of a text there. A translucent ground names what it lies `over`. */
const GROUNDS = [
  {
    token: "page",
    rule: "#settings",
    text: [
      "ink",
      "ink-2",
      "ink-3",
      "accent",
      "past-ink",
      "past-link",
      "mark-warn",
      "mark-bad",
    ],
    marks: ROW_MARKS,
  },
  {
    token: "page-hover",
    rule: '.rail-session:not([aria-current="true"]):hover',
    text: ["ink", "ink-2"],
    marks: ROW_MARKS,
  },
  {
    token: "bg",
    rule: "body",
    text: [
      "ink",
      "ink-2",
      "ink-3",
      "accent",
      "danger",
      "mark-warn",
      "mark-bad",
    ],
    marks: [...ROW_MARKS, ...STATE_MARKS],
  },
  {
    token: "bg-hover",
    rule: "button.grouped-row:hover",
    text: [
      "ink",
      "ink-2",
      "ink-3",
      "accent",
      "danger",
      "past-ink",
      "mark-warn",
      "mark-bad",
    ],
    marks: ROW_MARKS,
  },
  {
    token: "bg-selected",
    rule: ".picked",
    text: [
      "ink",
      "ink-2",
      "ink-3",
      "accent",
      "danger",
      "past-ink",
      "mark-good",
      "mark-bad",
    ],
    marks: ROW_MARKS,
  },
  {
    token: "tint-accent",
    rule: 'button.grouped-row[aria-current="true"]',
    text: ["ink", "ink-2", "ink-3", "accent"],
    marks: ROW_MARKS,
  },
  {
    token: "bg-raised",
    rule: ".sheet",
    text: [
      "ink",
      "ink-2",
      "ink-3",
      "accent",
      "mark-good",
      "mark-warn",
      "mark-bad",
    ],
    marks: ["edge", ...STATE_MARKS],
  },
  {
    token: "bg-head",
    rule: ".pane-head",
    text: [
      "ink",
      "ink-2",
      "ink-3",
      "accent",
      "needs-edge",
      "mark-warn",
      "mark-bad",
    ],
    marks: STATE_MARKS,
  },
  {
    token: "bg-sunken",
    rule: ".field",
    text: ["ink", "ink-2", "ink-3"],
    marks: ["edge"],
  },
  {
    token: "figure-ground",
    rule: ".meter",
    text: ["ink-2"],
    marks: ["figure-edge", "mark-good"],
  },
  {
    token: "fill",
    rule: ".choice-track",
    text: ["ink-2", "accent"],
    marks: ["edge", "ink-3"],
  },
  {
    token: "bg-track-selected",
    rule: ".choice-track > label:has(input:checked)",
    text: ["ink"],
  },
  { token: "tint-neutral", rule: ".chip", text: ["ink", "ink-2"] },
  { token: "tint-ok", rule: ".chip.ok", text: ["ink", "ink-3", "mark-good"] },
  { token: "tint-warn", rule: ".chip.warn", text: ["ink", "mark-warn"] },
  { token: "tint-bad", rule: ".chip.bad", text: ["ink", "ink-3", "mark-bad"] },
  { token: "tint-turn", rule: ".chip.merged, .chip.turn", text: ["mark-turn"] },
  { token: "needs", rule: ".count", text: ["needs-ink"] },
  { token: "fill", rule: ".count.quiet", text: ["ink-2"] },
  { token: "accent", rule: ".btn.primary", text: ["accent-ink"] },
  {
    token: "accent-hover",
    rule: '.btn.primary:where(:not(:disabled, [aria-disabled="true"])):hover',
    text: ["accent-ink"],
  },
  {
    token: "line-strong",
    rule: '.btn.primary:disabled, .btn.primary[aria-disabled="true"]',
    text: ["ink-2"],
  },
  {
    token: "well",
    over: "bg",
    rule: ".report-body pre, .report-table",
    text: ["ink", "ink-2", "accent"],
  },
  {
    token: "well",
    over: "bg-raised",
    rule: ".timeline-command",
    text: ["ink"],
  },
  { token: "well", over: "page", rule: ".start-output", text: ["ink-2"] },
  /* Anything of the page scrolls under this one: a text is the worst of it, and a count. */
  { token: "places-body", over: "ink", rule: ".places-bar", text: ["ink-2"] },
  { token: "places-body", over: "needs", rule: ".places-bar", text: ["ink-2"] },
];

/* What is filled and never written on. */
const WITHOUT_TEXT = {
  line: "a line that parts two things",
  edge: "the grip of a line that can be dragged",
  "ink-3": "the knob of a switch that is off",
  "accent-ink": "the knob of a switch that is on",
  "mark-good": "the amount of a bar",
  dim: "what covers the page under a sheet",
  "qr-bg": "the ground of a picture to scan",
  "term-bg": "the terminal, which has colours of its own",
};

/* The rules that draw something paler than its colour. None of them holds a text. */
const PALER_WITHOUT_TEXT = [
  ".choice-track input",
  '.pending-image[data-state="sending"] img',
];

const TOKENS = withoutComments(
  fs.readFileSync(path.join(STYLES, "tokens.css"), "utf8"),
);

const LIGHT = tokensOf(":root");
const THEMES = {
  light: LIGHT,
  "dark by the system": {
    ...LIGHT,
    ...tokensOf(':root:not([data-theme="light"])'),
  },
  "dark by choice": { ...LIGHT, ...tokensOf(':root[data-theme="dark"]') },
};

const RULES = ["base.css", "layout.css", "components.css"].flatMap((file) =>
  [
    ...withoutComments(
      fs.readFileSync(path.join(STYLES, file), "utf8"),
    ).matchAll(/([^{};]+)(\{[^{}]*\})/g),
  ].map(([, selector, body]) => ({
    selector: selector.trim().replace(/\s+/g, " "),
    declared: declarations(body),
  })),
);

function tokensOf(selector) {
  return Object.fromEntries(
    ruleOf(TOKENS, selector).map(({ property, value }) => [
      property.replace(/^--/, ""),
      value,
    ]),
  );
}

/* The colour as red, green, blue and how much it covers, or null where the value is no colour. */
function colourOf(theme, token) {
  const value = theme[token];
  const other = value?.match(/^var\(--([\w-]+)\)$/);
  if (other) return colourOf(theme, other[1]);
  const hex = value?.match(/^#([\da-f]{2})([\da-f]{2})([\da-f]{2})$/i);
  if (hex) return [...hex.slice(1).map((part) => parseInt(part, 16)), 1];
  const rgb = value?.match(/^rgb\((\d+) (\d+) (\d+) \/ ([\d.]+)\)$/);
  return rgb ? rgb.slice(1).map(Number) : null;
}

function laidOver(top, below) {
  const share = top[3];
  return below.map((part, index) =>
    index === 3 ? 1 : top[index] * share + part * (1 - share),
  );
}

function luminance(colour) {
  const [red, green, blue] = colour.slice(0, 3).map((part) => {
    const share = part / 255;
    return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

function contrast(theme, ink, { token, over }) {
  const own = colourOf(theme, token);
  const ground = over ? laidOver(own, colourOf(theme, over)) : own;
  assert.strictEqual(ground[3], 1, `--${token} names what it lies over`);
  const [darker, lighter] = [colourOf(theme, ink), ground]
    .map(luminance)
    .sort((one, other) => one - other);
  return (lighter + 0.05) / (darker + 0.05);
}

/* Each pair under `least` in a theme, with its contrast rounded down. */
function tooFaint(inksOf, least) {
  return Object.entries(THEMES).flatMap(([name, theme]) =>
    GROUNDS.flatMap((ground) =>
      inksOf(ground)
        .map((ink) => ({ ink, figure: contrast(theme, ink, ground) }))
        .filter(({ figure }) => figure < least)
        .map(({ ink, figure }) => {
          const under = ground.over ? ` over --${ground.over}` : "";
          const shown = (Math.floor(figure * 100) / 100).toFixed(2);
          return `${name}: --${ink} on --${ground.token}${under} is ${shown}`;
        }),
    ),
  );
}

/* The colours among the tokens that the rule sets with one of these properties. */
function coloursSet({ declared }, properties) {
  return declared
    .filter(({ property }) => properties.includes(property))
    .flatMap(({ value }) => [...value.matchAll(/var\(--([\w-]+)\)/g)])
    .map(([, token]) => token)
    .filter((token) => colourOf(LIGHT, token));
}

const inksSet = (rule) => coloursSet(rule, ["color"]);
const groundsSet = (rule) =>
  coloursSet(rule, ["background", "background-color", "background-image"]);

function assertSets(selector, token, tokensSet) {
  const rules = RULES.filter((rule) => rule.selector === selector);
  assert.ok(rules.length > 0, `there is no rule ${selector}`);
  assert.ok(
    rules.some((rule) => tokensSet(rule).includes(token)),
    `${selector} does not set --${token}`,
  );
}

test("every text of the page has a contrast of at least 4.5 to its ground", () => {
  assert.deepStrictEqual(
    tooFaint(({ text }) => text, LEAST_FOR_TEXT),
    [],
  );
});

test("every mark of the page has a contrast of at least 3 to its ground", () => {
  assert.deepStrictEqual(
    tooFaint(({ marks = [] }) => marks, LEAST_FOR_MARKS),
    [],
  );
});

test("a warning is not in a colour of what waits for the user", () => {
  for (const [name, theme] of Object.entries(THEMES))
    for (const token of ["needs", "needs-edge"])
      assert.notDeepStrictEqual(
        colourOf(theme, "mark-warn"),
        colourOf(theme, token),
        `${name}: --mark-warn is --${token}`,
      );
});

test("every colour of the table is set by the rule it names", () => {
  for (const [ink, selector] of Object.entries(INKS))
    assertSets(selector, ink, inksSet);
  for (const [shape, selector] of Object.entries(SHAPES))
    assertSets(selector, shape, (rule) =>
      coloursSet(rule, ["border", "box-shadow", "background", "stroke"]),
    );
  for (const { token, rule } of GROUNDS) assertSets(rule, token, groundsSet);
  for (const { text, marks = [] } of GROUNDS) {
    for (const ink of text) assert.ok(ink in INKS, `--${ink} has no rule`);
    for (const ink of marks)
      assert.ok(ink in INKS || ink in SHAPES, `--${ink} has no rule`);
  }
});

test("every ink and every ground of the page is in the table", () => {
  const inks = new Set(
    GROUNDS.flatMap(({ text, marks = [] }) => [...text, ...marks]),
  );
  const grounds = new Set([
    ...GROUNDS.map(({ token }) => token),
    ...Object.keys(WITHOUT_TEXT),
  ]);

  for (const rule of RULES) {
    for (const ink of inksSet(rule))
      assert.ok(inks.has(ink), `${rule.selector} writes in --${ink}`);
    for (const ground of groundsSet(rule))
      assert.ok(grounds.has(ground), `${rule.selector} is filled --${ground}`);
  }
});

test("a rule that sets an ink and a ground has its pair in the table", () => {
  for (const rule of RULES)
    for (const ground of groundsSet(rule))
      for (const ink of inksSet(rule))
        assert.ok(
          GROUNDS.some(
            ({ token, text }) => token === ground && text.includes(ink),
          ),
          `${rule.selector} writes in --${ink} on --${ground}`,
        );
});

test("the page writes and fills in the colours of its tokens alone", () => {
  const KEYWORDS = ["inherit", "transparent", "currentColor", "none"];
  for (const { selector, declared } of RULES)
    for (const { property, value } of declared)
      if (/^(color|background(-color|-image)?)$/.test(property))
        assert.ok(
          KEYWORDS.includes(value) || /var\(--/.test(value),
          `${selector} has the ${property} ${value}`,
        );
});

test("no text is drawn paler than its colour", () => {
  const paler = RULES.filter(({ declared }) =>
    declared.some(
      ({ property, value }) => property === "opacity" && Number(value) !== 1,
    ),
  ).map(({ selector }) => selector);

  assert.deepStrictEqual([...new Set(paler)].sort(), PALER_WITHOUT_TEXT);
});
