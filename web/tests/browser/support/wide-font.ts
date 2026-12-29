import type { Page } from "@playwright/test";

import { expect } from "./test";

/* Fonts of which a machine has at least one, by their PostScript names. Each is enlarged until its
   regular face is a little wider than bold DejaVu Sans, the widest of them, so that a page is
   equally wide with any one of them. */
const SIZE_ADJUST = {
  DejaVuSans: "115%",
  LiberationSans: "130%",
  "NotoSans-Regular": "125%",
};

/** What "Needs you" measures in bold DejaVu Sans, in whole CSS px. */
const WIDE = 76;

/**
 * Sets the page's text in a wide font from now on: an enlarged one, for the cases that ask for it,
 * on any machine. To run whole files in a real font as it is, name it in BROWSER_SUITE_FONT.
 */
export async function useWideFont(page: Page): Promise<void> {
  const names = Object.keys(SIZE_ADJUST);
  const faces = Object.entries(SIZE_ADJUST).map(
    ([name, adjust]) =>
      `@font-face { font-family: "Wide ${name}"; src: local("${name}"); size-adjust: ${adjust}; }`,
  );
  const families = names.map((name) => `"Wide ${name}"`).join(", ");
  await page.addStyleTag({
    content: `${faces.join("\n")}\n:root { --font-sans: ${families}; }`,
  });

  const width = await page.evaluate(async () => {
    const wide = [...document.fonts].filter(({ family }) =>
      family.includes("Wide "),
    );
    /* The face of a font that the machine does not have fails to load. */
    await Promise.allSettled(wide.map((face) => face.load()));
    const words = document.createElement("span");
    words.textContent = "Needs you";
    words.style.cssText =
      "position: absolute; font-size: var(--text-small); font-weight: 600; white-space: nowrap";
    document.body.append(words);
    const { width } = words.getBoundingClientRect();
    words.remove();
    return width;
  });
  expect(
    width,
    `the width of "Needs you" in the wide font, which needs one of ${names.join(", ")}`,
  ).toBeGreaterThanOrEqual(WIDE);
}
