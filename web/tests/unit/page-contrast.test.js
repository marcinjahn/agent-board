/* That what the page writes and draws can be told from what it stands on, in every theme. Which
   ground lies under a text follows from how the page is nested, which no style sheet says: the pairs
   are a table here, tied to the rules that set their colours. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

import { STYLES } from "./page-files.js";
import { declarations, withoutComments } from "./style-rules.js";
import { colourOf, contrast, LIGHT, THEMES } from "./theme-colours.js";

const LEAST_FOR_TEXT = 4.5;
const LEAST_FOR_MARKS = 3;

/* The inputs that stand on an open on-screen keyboard, and their round buttons. */
const KEYBOARD_LOOK =
  ".wrap[data-keyboard] :is(.control-input, .overview-foot[data-floating])";
const KEYBOARD_BUTTON = `${KEYBOARD_LOOK} :is(.image-add, .message-close)`;

/* The words that a subscription running out marks, as the two rules that colour them are read. */
const MARKED_WORDS =
  ".usage-name > span, .usage-percent > span, .usage-account h4, .usage-rest, .usage-more";
const NEARLY_USED_UP_WORDS = `:is( ${MARKED_WORDS} )[data-level="nearly_used_up"]`;
const USED_UP_WORDS = `:is( ${MARKED_WORDS} )[data-level="used_up"]`;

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
  "usage-warn": NEARLY_USED_UP_WORDS,
  "key-ink": ".key",
  "key-ink-off": '.key:is(:disabled, [aria-disabled="true"])',
  "keyboard-ink": `${KEYBOARD_LOOK} .field`,
  "keyboard-ink-off": `${KEYBOARD_LOOK} .field:disabled, ${KEYBOARD_LOOK} .field::placeholder`,
};

/* The marks that are an edge or a filled shape, each with a rule that draws it. */
const SHAPES = {
  edge: ".field",
  "figure-edge": ".meter",
  "needs-edge": ".grouped-mark.needs .edged",
  "ink-3": ".switch.drawn::before",
  "accent-ink": ".switch.drawn:checked::before",
  "tag-sky": ".tag-sky::before",
  "tag-teal": ".tag-teal::before",
  "tag-lime": ".tag-lime::before",
  "tag-pink": ".tag-pink::before",
  "tag-purple": ".tag-purple::before",
};

/* The fields that show no --edge, each with what tells it instead. */
const FIELDS_WITHOUT_EDGE = {
  ".message-box .field":
    "a filled pill with its placeholder between two buttons, with an edge where more contrast is asked for",
};

const TAGS = ["tag-sky", "tag-teal", "tag-lime", "tag-pink", "tag-purple"];

/* The marks of a list's row whose ink is no ink of a text there. */
const ROW_MARKS = [
  ...TAGS,
  "needs-edge",
  "accent",
  "mark-good",
  "mark-warn",
  "mark-idle",
  "edge",
  "figure-edge",
];

const STATE_MARKS = [
  "mark-idle",
  "mark-good",
  "mark-warn",
  "mark-bad",
  "mark-turn",
];

/* The rule of what floats over the page of a phone and lets it through. */
const TRANSLUCENT = ".places-bar, .message-button";

const PRIMARY_OFF = '.btn.primary:disabled, .btn.primary[aria-disabled="true"]';

/* What the message field and the round buttons beside it are filled in. */
const MESSAGE_CONTROLS = [
  ".message-box .field",
  ":where(.message-box) .image-add, .message-close",
];

/* A face of the key row, with the label of a live key on it. `off` is that of a key that cannot be
   pressed, which only a face at rest has. */
const keyFace = (token, rule, off) => ({
  token,
  rule,
  text: ["key-ink"],
  ...(off && { off: ["key-ink-off"] }),
});

const LETTER_AT_REST = keyFace(
  "key-letter",
  '.key[data-kind="letter"] > .key-face',
  true,
);
const FUNCTION_AT_REST = keyFace(
  "key-function",
  '.key[data-kind="function"] > .key-face',
  true,
);

/* The faces of each look of the keys. While the keyboard is open the round buttons are function keys,
   and a pressed key takes the face of the other kind. */
const KEY_LOOKS = {
  page: {
    atRest: [LETTER_AT_REST, FUNCTION_AT_REST],
    pressed: [
      keyFace(
        "key-pressed",
        '.key:active:not(:disabled, [aria-disabled="true"]) > .key-face',
      ),
    ],
  },
  keyboard: {
    atRest: [
      LETTER_AT_REST,
      FUNCTION_AT_REST,
      keyFace("key-function", KEYBOARD_BUTTON, true),
    ],
    pressed: [
      keyFace(
        "key-function",
        '.wrap[data-keyboard] .control-input .key[data-kind="letter"]:active:not(:disabled, [aria-disabled="true"]) > .key-face',
      ),
      keyFace(
        "key-letter",
        '.wrap[data-keyboard] .control-input .key[data-kind="function"]:active:not(:disabled, [aria-disabled="true"]) > .key-face',
      ),
      keyFace(
        "key-letter",
        `${KEYBOARD_BUTTON}:active:not(:disabled, [aria-disabled="true"])`,
      ),
    ],
  },
};

const facesOf = ({ atRest, pressed }) => [...atRest, ...pressed];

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
    marks: ["edge", ...STATE_MARKS, ...TAGS],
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
    marks: [...STATE_MARKS, ...TAGS],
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
    token: "primary-off",
    rule: PRIMARY_OFF,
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
  ...["ink", "needs", "bg", "page"].map((over) => ({
    token: "places-body",
    over,
    rule: TRANSLUCENT,
    text: ["ink", "ink-2"],
    marks: ["ink-3", "accent", "mark-warn", "mark-bad"],
  })),
  {
    token: "tint-warn",
    rule: ".overview-foot[data-floating] .hint.warn",
    text: ["mark-warn"],
  },
  {
    token: "tint-bad",
    rule: ".overview-foot[data-floating] .hint.bad",
    text: ["mark-bad"],
  },
  {
    token: "usage-warn-tint",
    rule: NEARLY_USED_UP_WORDS,
    text: ["usage-warn"],
  },
  {
    token: "mark-warn",
    rule: '.message-mark[data-mark="warn"]',
    text: ["accent-ink"],
  },
  {
    token: "mark-bad",
    rule: '.message-mark[data-mark="bad"]',
    text: ["accent-ink"],
  },
  ...new Set(Object.values(KEY_LOOKS).flatMap(facesOf)),
  { token: "keyboard-ground", rule: KEYBOARD_LOOK, text: ["ink", "ink-2"] },
  /* The message box, whose placeholder and whose icon while it is off are in --ink-3. */
  {
    token: "message-fill",
    rule: MESSAGE_CONTROLS[0],
    text: ["ink", "ink-3"],
    marks: ["edge"],
  },
  {
    token: "message-fill",
    rule: MESSAGE_CONTROLS[1],
    text: ["ink", "ink-2", "ink-3"],
  },
  {
    token: "bg",
    rule: ".overview-foot:not([data-floating]) .field, :where(.overview-foot:not([data-floating])) .image-add",
    text: ["ink", "ink-3"],
    marks: ["edge"],
  },
  {
    token: "keyboard-field",
    rule: `${KEYBOARD_LOOK} .field`,
    text: ["keyboard-ink", "keyboard-ink-off"],
    marks: ["edge"],
  },
];

/* What a paused or a silenced session adds to its row, each with the rule that sets its ink. The
   count is written on its own ground, and the shape of that one is told by its figure. */
const PAUSED_AND_SILENCED_MARKS = {
  "the grey count": {
    ink: "ink-2",
    rule: ".count.quiet",
    least: LEAST_FOR_TEXT,
  },
  "the grey square": {
    ink: "mark-idle",
    rule: ".grouped-mark.idle",
    least: LEAST_FOR_MARKS,
  },
  "the crossed bell": {
    ink: "mark-idle",
    rule: ".grouped-mark.idle",
    least: LEAST_FOR_MARKS,
  },
  "the bars": {
    ink: "mark-idle",
    rule: ".grouped-mark.idle",
    least: LEAST_FOR_MARKS,
  },
};

/* The grounds of a row: plain, hovered and chosen. */
const ROW_GROUNDS = ["bg", "bg-hover", "tint-accent"];

/* What is filled and never written on. */
const WITHOUT_TEXT = {
  line: "a line that parts two things",
  edge: "the grip of a line that can be dragged",
  "ink-2": "the amount of a usage bar",
  "ink-3": "the knob of a switch that is off",
  "accent-ink": "the knob of a switch that is on",
  "mark-good": "the amount of a bar",
  "usage-warn-fill": "the amount of a usage bar that is nearly full",
  "figure-edge": "the edge of what a row's bar leaves unfilled",
  "mark-idle": "the mark on a tab of a silenced session",
  ...Object.fromEntries(TAGS.map((tag) => [tag, "a tag edge or its square"])),
  dim: "what covers the page under a sheet",
  "qr-bg": "the ground of a picture to scan",
  "term-bg": "the terminal, which has colours of its own",
};

/* The rules that draw something paler than its colour, or not at all. None of them shows a text. */
const PALER_WITHOUT_TEXT = [
  ".choice-track input",
  '.overview-foot[data-floating="closed"]',
  '.pending-image[data-state="sending"] img',
  ".places-row[data-message-open] > *",
  '.wrap:not([data-keyboard]) .overview-foot[data-floating="closed"] :is(.message-close, .overview-foot-line, .delivery-box > *)',
  ".grouped-rows > li[data-arrived]::after",
];

/* The ends and steps of a fade, which passes: a sheet that comes or goes, and the frames of the
   animations. */
const PALER_IN_A_FADE = [
  ".sheet[open]",
  ".sheet[open]::backdrop",
  ".sheet:not([open])",
  ".sheet:not([open])::backdrop",
  "from",
  "0%, 45%",
  "50%",
];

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

/* The tokens that the keyboard's look sets for the keys. */
function keyboardTokens() {
  const set = Object.fromEntries(
    RULES.filter(({ selector }) => selector === KEYBOARD_LOOK)
      .flatMap(({ declared }) => declared)
      .filter(({ property }) => property.startsWith("--key-"))
      .map(({ property, value }) => [property.replace(/^--/, ""), value]),
  );
  for (const { token, text, off = [] } of facesOf(KEY_LOOKS.keyboard))
    for (const own of [token, ...text, ...off])
      assert.ok(own in set, `${KEYBOARD_LOOK} does not set --${own}`);
  return set;
}

/* Each look of the keys in each theme. */
function keyLooks() {
  const keyboard = keyboardTokens();
  return Object.entries(THEMES).flatMap(([name, theme]) => [
    { name: `${name}, the page's look`, theme, ...KEY_LOOKS.page },
    {
      name: `${name}, the keyboard's look`,
      theme: { ...theme, ...keyboard },
      ...KEY_LOOKS.keyboard,
    },
  ]);
}

test("every label of a key has a contrast of at least 4.5 to its face while the keyboard is open", () => {
  const keyboard = keyboardTokens();
  for (const [name, theme] of Object.entries(THEMES))
    for (const face of facesOf(KEY_LOOKS.keyboard)) {
      const figure = contrast({ ...theme, ...keyboard }, "key-ink", face);
      assert.ok(
        figure >= LEAST_FOR_TEXT,
        `${name}: --key-ink on --${face.token} is ${figure}`,
      );
    }
});

test("the label of a key that cannot be pressed is plainly weaker than a live one and can still be read", () => {
  for (const { name, theme, atRest } of keyLooks())
    for (const face of atRest) {
      const live = contrast(theme, "key-ink", face);
      const off = contrast(theme, "key-ink-off", face);
      assert.ok(
        off >= LEAST_FOR_MARKS && off <= 0.5 * live,
        `${name}: on --${face.token} the label that is off is ${off}, the live one ${live}`,
      );
    }
});

test("a pressed key of the page stands apart from both faces at rest, and those from each other", () => {
  const [pressed] = KEY_LOOKS.page.pressed;
  for (const [name, theme] of Object.entries(THEMES)) {
    for (const face of KEY_LOOKS.page.atRest) {
      const figure = contrast(theme, pressed.token, face);
      assert.ok(
        figure >= 1.5,
        `${name}: --${pressed.token} to --${face.token} is ${figure}`,
      );
    }
    const kinds = contrast(theme, LETTER_AT_REST.token, FUNCTION_AT_REST);
    assert.ok(kinds >= 1.3, `${name}: the two faces at rest are ${kinds}`);
  }
});

test("every mark of the page has a contrast of at least 3 to its ground", () => {
  assert.deepStrictEqual(
    tooFaint(({ marks = [] }) => marks, LEAST_FOR_MARKS),
    [],
  );
});

test("every field has its edge but those named here, which have it where more contrast is asked for", () => {
  const borderOf = ({ declared }) =>
    declared.filter(({ property }) => /^border(-color)?$/.test(property));
  const fields = RULES.filter(({ selector }) =>
    /\.field(:[^ ]+)?$/.test(selector),
  );
  const edgeless = fields
    .filter((rule) =>
      borderOf(rule).some(({ value }) => /transparent|none|^0/.test(value)),
    )
    .map(({ selector }) => selector);
  assert.deepStrictEqual(edgeless, Object.keys(FIELDS_WITHOUT_EDGE));

  for (const selector of edgeless)
    assertSets(selector, "edge", (rule) => coloursSet(rule, ["border-color"]));
});

test("the message field and the round buttons beside it stand apart from the box they are in", () => {
  for (const selector of MESSAGE_CONTROLS)
    assertSets(selector, "message-fill", groundsSet);
  for (const [name, theme] of Object.entries(THEMES)) {
    const figure = contrast(theme, "message-fill", { token: "bg-raised" });
    assert.ok(figure >= 1.15, `${name}: the fill on the box is ${figure}`);
  }
});

test("a main button that cannot be pressed stands apart from what it lies on, and is weaker than a live one", () => {
  for (const [name, theme] of Object.entries(THEMES))
    for (const token of ["bg", "bg-raised", "keyboard-ground"]) {
      const off = contrast(theme, "primary-off", { token });
      const live = contrast(theme, "accent", { token });
      assert.ok(
        off >= 1.3 && off <= 0.5 * live,
        `${name}: on --${token} the button that is off is ${off}, the live one ${live}`,
      );
    }
});

test("what tells a paused or a silenced row is plain on each ground of a row", () => {
  for (const [mark, { ink, rule, least }] of Object.entries(
    PAUSED_AND_SILENCED_MARKS,
  )) {
    assertSets(rule, ink, inksSet);
    for (const token of ROW_GROUNDS)
      for (const [name, theme] of Object.entries(THEMES)) {
        const figure = contrast(theme, ink, { token });
        assert.ok(
          figure >= least,
          `${name}: ${mark} on --${token} is ${figure}`,
        );
      }
  }
});

test("the mark on a tab is plain on the page, also while the tab is hovered", () => {
  for (const [rule, token, property] of [
    [".place-mark", "needs-edge", "box-shadow"],
    [".place-mark.quiet", "mark-idle", "background"],
  ]) {
    assertSets(rule, token, (found) => coloursSet(found, [property]));
    for (const ground of ["page", "page-hover"])
      for (const [name, theme] of Object.entries(THEMES)) {
        const figure = contrast(theme, token, { token: ground });
        assert.ok(
          figure >= LEAST_FOR_MARKS,
          `${name}: ${rule} on --${ground} is ${figure}`,
        );
      }
  }
});

/* The strip and the line stand on a surface, and the dot may stand on any of the layers. */
test("what the usage strip and the usage line draw is plain on its ground", () => {
  for (const [rule, token, property, grounds] of [
    [".usage-amount", "ink-2", "background", ["fill"]],
    [
      ".usage-graph",
      "accent",
      "stroke",
      ["bg", "bg-hover", "bg-raised", "bg-selected"],
    ],
    [
      ".usage-dot",
      "accent",
      "background",
      ["page", "bg", "bg-hover", "bg-raised", "bg-selected"],
    ],
  ]) {
    assertSets(rule, token, (found) => coloursSet(found, [property]));
    for (const ground of grounds)
      for (const [name, theme] of Object.entries(THEMES)) {
        const figure = contrast(theme, token, { token: ground });
        assert.ok(
          figure >= LEAST_FOR_MARKS,
          `${name}: ${rule} on --${ground} is ${figure}`,
        );
      }
  }
});

test("what marks a subscription that is running out is plain in the strip, the line and the view", () => {
  /* What a bar's track lies on. */
  const surfaces = ["page", "bg", "bg-hover", "bg-raised", "bg-selected"];
  for (const [words, level, ground, ink, fill] of [
    [
      NEARLY_USED_UP_WORDS,
      "nearly_used_up",
      "usage-warn-tint",
      "usage-warn",
      "usage-warn-fill",
    ],
    [USED_UP_WORDS, "used_up", "tint-bad", "mark-bad", "mark-bad"],
  ]) {
    const amount = `.usage-amount[data-level="${level}"]`;
    assertSets(words, ground, groundsSet);
    assertSets(words, ink, inksSet);
    assertSets(amount, fill, groundsSet);
    for (const [name, theme] of Object.entries(THEMES)) {
      const written = contrast(theme, ink, { token: ground });
      assert.ok(
        written >= LEAST_FOR_TEXT,
        `${name}: --${ink} on --${ground} is ${written}`,
      );
      for (const surface of surfaces) {
        const filled = contrast(theme, fill, { token: surface });
        assert.ok(
          filled >= LEAST_FOR_MARKS,
          `${name}: --${fill} on --${surface} is ${filled}`,
        );
      }
    }
  }
});

test("a subscription nearly used up is orange, and apart from one used up", () => {
  for (const [name, theme] of Object.entries(THEMES))
    for (const token of ["usage-warn", "usage-warn-fill"]) {
      const hue = hueOf(colourOf(theme, token));
      assert.ok(hue >= 20 && hue <= 40, `${name}: --${token} has hue ${hue}`);
      const apart = hue - hueOf(colourOf(theme, "mark-bad"));
      assert.ok(apart >= 20, `${name}: --${token} is ${apart} from red`);
    }
});

/* In degrees, of a colour that is not grey; red is 0. */
function hueOf([red, green, blue]) {
  const most = Math.max(red, green, blue);
  const range = most - Math.min(red, green, blue);
  const sixths =
    most === red
      ? (green - blue) / range
      : most === green
        ? 2 + (blue - red) / range
        : 4 + (red - green) / range;
  return (sixths * 60 + 360) % 360;
}

test("the words and figures of the usage parts are plain on their grounds", () => {
  for (const [rule, ink, grounds] of [
    [".usage-label", "ink-3", ["bg", "bg-hover", "bg-selected"]],
    [".usage-words", "ink-2", ["bg", "bg-hover", "bg-selected"]],
    [".usage-more", "ink-2", ["fill"]],
    [
      ".session-figure",
      "ink-3",
      ["bg", "bg-hover", "bg-selected", "tint-accent"],
    ],
    [".head-figure", "ink-3", ["page", "bg"]],
    [".usage-quiet", "ink-2", ["bg-raised"]],
    [".usage-note", "ink-3", ["bg-raised"]],
    [".usage-activity", "ink-3", ["bg-raised"]],
    [".usage-fact", "ink-3", ["bg-raised"]],
    [".usage-now", "ink-3", ["bg-raised"]],
    [".usage-plot-words", "ink-3", ["bg-raised"]],
    [".usage-plot-times", "ink-3", ["bg-raised"]],
    [".usage-use-head", "ink-3", ["bg-raised"]],
    [".usage-use-words", "ink-3", ["bg-raised"]],
    [".usage-use-other", "ink-2", ["bg-raised"]],
    [".usage-scale", "ink-2", ["bg-raised"]],
  ]) {
    const rules = RULES.filter(({ selector }) =>
      selector.split(", ").includes(rule),
    );
    assert.ok(
      rules.some((found) => inksSet(found).includes(ink)),
      `${rule} does not write in --${ink}`,
    );
    for (const ground of grounds)
      for (const [name, theme] of Object.entries(THEMES)) {
        const figure = contrast(theme, ink, { token: ground });
        assert.ok(
          figure >= LEAST_FOR_TEXT,
          `${name}: ${rule} on --${ground} is ${figure}`,
        );
      }
  }
});

/* The fill under a large plot is the line's own colour, thinned, on the sheet. */
test("a plot's line is plain on the fill under it", () => {
  assertSets(".usage-graph > polygon", "accent", (rule) =>
    coloursSet(rule, ["fill"]),
  );
  const share = RULES.filter(
    ({ selector }) => selector === ".usage-graph > polygon",
  )
    .flatMap(({ declared }) => declared)
    .find(({ property }) => property === "fill-opacity").value;

  for (const [name, theme] of Object.entries(THEMES)) {
    const [red, green, blue] = colourOf(theme, "accent");
    const filled = {
      ...theme,
      "plot-fill": `rgb(${red} ${green} ${blue} / ${share})`,
    };
    const figure = contrast(filled, "accent", {
      token: "plot-fill",
      over: "bg-raised",
    });
    assert.ok(
      figure >= LEAST_FOR_MARKS,
      `${name}: --accent on the fill is ${figure}`,
    );
  }
});

/* A thicker ring would leave so little amber that the mark is read by its dark edge. */
test("the mark on a tab is filled as the count is, inside a thin ring", () => {
  for (const selector of [".count", ".place-mark"])
    assertSets(selector, "needs", groundsSet);

  const [ring] = RULES.filter(({ selector }) => selector === ".place-mark")
    .flatMap(({ declared }) => declared)
    .filter(({ property }) => property === "box-shadow");
  const [, width] = ring.value.match(/^inset 0 0 0 (\d+)px var\(--[\w-]+\)$/);
  assert.ok(Number(width) <= 1, `the ring of .place-mark is ${width}px thick`);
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
  for (const { text, off = [], marks = [] } of GROUNDS) {
    for (const ink of [...text, ...off])
      assert.ok(ink in INKS, `--${ink} has no rule`);
    for (const ink of marks)
      assert.ok(ink in INKS || ink in SHAPES, `--${ink} has no rule`);
  }
});

test("every ink and every ground of the page is in the table", () => {
  const inks = new Set(
    GROUNDS.flatMap(({ text, off = [], marks = [] }) => [
      ...text,
      ...off,
      ...marks,
    ]),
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

  assert.deepStrictEqual(
    [...new Set(paler)].sort(),
    [...PALER_WITHOUT_TEXT, ...PALER_IN_A_FADE].sort(),
  );
});
