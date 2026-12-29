/* That the session tags can be told from what they stand on, from each other, also by eyes that see
   fewer colours, and from the colours of the states. */

import assert from "node:assert";
import { test } from "vitest";

import words from "../fixtures/session-tags.json";
import { colourOf, contrast, linearOf, THEMES } from "./theme-colours.js";

const LEAST_CONTRAST = 3;
const LEAST_DISTANCE = 8;

const TAGS = words.words.map((word) => `tag-${word}`);
const GROUNDS = [
  "page",
  "page-hover",
  "bg",
  "bg-hover",
  "bg-head",
  "bg-selected",
  "tint-accent",
];
const STATES = ["needs", "mark-good", "mark-warn", "mark-bad"];

/* What an eye without one kind of cone sees of linear red, green and blue: the matrices of Machado,
   Oliveira and Fernandes (2009) for a full loss. */
const SIGHTS = {
  "normal vision": [
    [1, 0, 0],
    [0, 1, 0],
    [0, 0, 1],
  ],
  protanopia: [
    [0.152286, 1.052583, -0.204868],
    [0.114503, 0.786281, 0.099216],
    [-0.003882, -0.048116, 1.051998],
  ],
  deuteranopia: [
    [0.367322, 0.860646, -0.227968],
    [0.280085, 0.672501, 0.047413],
    [-0.01182, 0.04294, 0.968881],
  ],
  tritanopia: [
    [1.255528, -0.076749, -0.178779],
    [-0.078411, 0.930809, 0.147602],
    [0.004733, 0.691367, 0.3039],
  ],
};

const CONES_OF_LINEAR = [
  [0.4122214708, 0.5363325363, 0.0514459929],
  [0.2119034982, 0.6806995451, 0.1073969566],
  [0.0883024619, 0.2817188376, 0.6299787005],
];
const OKLAB_OF_CONES = [
  [0.2104542553, 0.793617785, -0.0040720468],
  [1.9779984951, -2.428592205, 0.4505937099],
  [0.0259040371, 0.7827717662, -0.808675766],
];

function times(matrix, vector) {
  return matrix.map((row) =>
    row.reduce((sum, factor, index) => sum + factor * vector[index], 0),
  );
}

function seenAs(colour, sight) {
  const seen = times(sight, linearOf(colour)).map((part) =>
    Math.min(1, Math.max(0, part)),
  );
  return times(OKLAB_OF_CONES, times(CONES_OF_LINEAR, seen).map(Math.cbrt));
}

/* The distance in OKLab, times 100. */
function distance(theme, one, other, sight = SIGHTS["normal vision"]) {
  const [a, b] = [one, other].map((token) =>
    seenAs(colourOf(theme, token), sight),
  );
  return 100 * Math.hypot(...a.map((part, index) => part - b[index]));
}

const PAIRS = TAGS.flatMap((tag, index) =>
  TAGS.slice(index + 1).map((other) => [tag, other]),
);

for (const [name, theme] of Object.entries(THEMES)) {
  test(`${name}: a tag has a contrast of at least 3 to every ground it stands on`, () => {
    for (const tag of TAGS)
      for (const token of GROUNDS) {
        const figure = contrast(theme, tag, { token });
        assert.ok(
          figure >= LEAST_CONTRAST,
          `--${tag} on --${token} is ${figure.toFixed(2)}`,
        );
      }
  });

  for (const [seen, sight] of Object.entries(SIGHTS))
    test(`${name}: every two tags are apart in ${seen}`, () => {
      for (const [tag, other] of PAIRS) {
        const figure = distance(theme, tag, other, sight);
        assert.ok(
          figure >= LEAST_DISTANCE,
          `--${tag} and --${other} are ${figure.toFixed(2)} apart`,
        );
      }
    });

  test(`${name}: a tag is apart from the colours of the states`, () => {
    for (const tag of TAGS)
      for (const state of STATES) {
        const figure = distance(theme, tag, state);
        assert.ok(
          figure >= LEAST_DISTANCE,
          `--${tag} and --${state} are ${figure.toFixed(2)} apart`,
        );
      }
  });
}
