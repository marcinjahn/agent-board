import fs from "node:fs";
import path from "node:path";

import type { Browser } from "@playwright/test";

type InstalledFont = {
  /** Its regular face, as a variable font or as one file for each weight. */
  files: string[];
  /** Where Fedora and Ubuntu keep it. */
  directories: string[];
};

const TEXT_FONTS: Record<string, InstalledFont> = {
  "DejaVu Sans": {
    files: ["DejaVuSans.ttf"],
    directories: [
      "/usr/share/fonts/dejavu-sans-fonts",
      "/usr/share/fonts/truetype/dejavu",
    ],
  },
  "Noto Sans": {
    files: ["NotoSans[wght].ttf", "NotoSans-Regular.ttf"],
    directories: [
      "/usr/share/fonts/google-noto-vf",
      "/usr/share/fonts/truetype/noto",
    ],
  },
};

const MONOSPACE = "DejaVu Sans Mono";
const MONOSPACE_FONT: InstalledFont = {
  files: ["DejaVuSansMono.ttf"],
  directories: [
    "/usr/share/fonts/dejavu-sans-mono-fonts",
    "/usr/share/fonts/truetype/dejavu",
  ],
};

/** The font that BROWSER_SUITE_FONT names for the page's text, if it names one. */
export const suiteFont = (): string | undefined =>
  process.env.BROWSER_SUITE_FONT || undefined;

function directoryOf(name: string, { files, directories }: InstalledFont) {
  const found = directories.find((directory) =>
    files.some((file) => fs.existsSync(path.join(directory, file))),
  );
  if (!found)
    throw new Error(
      `BROWSER_SUITE_FONT needs the font ${name}, which this machine does not have: no ${files.join(" or ")} in ${directories.join(" or ")}.`,
    );
  return found;
}

/** The fontconfig file that gives a browser `font` for all text and one font for monospace. Throws
 * where the font is unknown or missing. */
export function fontConfiguration(font: string, cache: string): string {
  if (!Object.hasOwn(TEXT_FONTS, font))
    throw new Error(
      `BROWSER_SUITE_FONT names the font "${font}", which the suite does not know; it knows ${Object.keys(TEXT_FONTS).join(" and ")}.`,
    );
  const directories = new Set([
    directoryOf(font, TEXT_FONTS[font]),
    directoryOf(MONOSPACE, MONOSPACE_FONT),
  ]);
  const prefer = (family: string, preferred: string) => `
  <match target="pattern">
    <test name="family"><string>${family}</string></test>
    <edit name="family" mode="prepend" binding="strong"><string>${preferred}</string></edit>
  </match>`;
  /* Chromium asks for "sans" too, and what no rule names would get any font of the directories. */
  return `<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
${[...directories].map((directory) => `  <dir>${directory}</dir>`).join("\n")}
  <cachedir>${cache}</cachedir>${["system-ui", "sans-serif", "sans"].map((family) => prefer(family, font)).join("")}${prefer("monospace", MONOSPACE)}
  <match target="pattern">
    <edit name="family" mode="append_last"><string>${font}</string></edit>
  </match>
</fontconfig>
`;
}

/** Writes the fontconfig file for `font` and its cache into `directory` and returns the file's path,
 * which a browser takes from FONTCONFIG_FILE. */
export function writeFontConfiguration(
  font: string,
  directory: string,
): string {
  const file = path.join(directory, "fonts.conf");
  fs.writeFileSync(
    file,
    fontConfiguration(font, path.join(directory, "cache")),
  );
  return file;
}

/** Throws unless the browser draws the text of an empty board in the fonts that the run asks for. A
 * browser says nothing when it takes another font than it was told to. */
export async function checkSuiteFont(
  browser: Browser,
  address: string,
  font: string | undefined = suiteFont(),
): Promise<void> {
  if (!font) return;
  const page = await browser.newPage();
  try {
    await page.goto(address);
    await page.locator(".blank h1").waitFor();
    const devtools = await page.context().newCDPSession(page);
    await devtools.send("DOM.enable");
    await devtools.send("CSS.enable");
    const { root } = await devtools.send("DOM.getDocument");
    for (const { selector, wanted } of [
      { selector: ".blank h1", wanted: [font] },
      /* The regular face, and a command in the monospace font. */
      { selector: ".blank .goal", wanted: [font, MONOSPACE] },
    ]) {
      const { nodeId } = await devtools.send("DOM.querySelector", {
        nodeId: root.nodeId,
        selector,
      });
      const { fonts } = await devtools.send("CSS.getPlatformFontsForNode", {
        nodeId,
      });
      const used = new Set(fonts.map(({ familyName }) => familyName));
      if (
        used.size !== wanted.length ||
        !wanted.every((name) => used.has(name))
      )
        throw new Error(
          `BROWSER_SUITE_FONT asks for ${wanted.join(" and ")}, but the browser draws "${selector}" in ${[...used].join(" and ") || "no font"}.`,
        );
    }
  } finally {
    await page.close();
  }
}
