import type { Page } from "@playwright/test";

import { expect, test } from "./support/test";

/* A branch and the arrow between two fields, which status lines draw. */
const SYMBOLS = "\ue0a0\ue0b0";
/* The padlocks and the ends of the range that only Nerd Fonts 2 has. */
const OLDER_SYMBOLS = "\uf83d\uf83e\uf83f\uf840\uf534\uf8ff";

const FIRST_FONT = "SymbolsNFM";
const SECOND_FONT = "SymbolsNerdFontCompleteM-2048-em";

function fontsAskedFor(page: Page): string[] {
  const asked: string[] = [];
  page.on("request", (request) => {
    if (request.resourceType() === "font")
      asked.push(new URL(request.url()).pathname);
  });
  return asked;
}

function fontStates(page: Page): Promise<Record<string, string>> {
  return page.evaluate(() =>
    Object.fromEntries(
      [...document.fonts].map(({ family, status }) => [
        family.replaceAll('"', ""),
        status,
      ]),
    ),
  );
}

/** How many glyphs of a terminal row each font of the page drew, by its PostScript name. */
async function pageFontsOfRow(
  page: Page,
  row: number,
): Promise<Record<string, number>> {
  const devtools = await page.context().newCDPSession(page);
  await devtools.send("DOM.enable");
  await devtools.send("CSS.enable");
  const { root } = await devtools.send("DOM.getDocument", { depth: 0 });
  const { nodeId } = await devtools.send("DOM.querySelector", {
    nodeId: root.nodeId,
    selector: `#terminal-frame .xterm-rows > div:nth-child(${row})`,
  });
  const { fonts } = await devtools.send("CSS.getPlatformFontsForNode", {
    nodeId,
  });
  await devtools.detach();
  return Object.fromEntries(
    fonts
      .filter(({ isCustomFont }) => isCustomFont)
      .map(({ postScriptName, glyphCount }) => [postScriptName, glyphCount]),
  );
}

/** The size of the terminal's grid and of its first two rows, and how wide their text is. */
async function gridOf(page: Page) {
  const { textWidths, ...sizes } = await page
    .locator("#terminal-frame .xterm-screen")
    .evaluate((screen) => {
      const rows = [...screen.querySelectorAll(".xterm-rows > div")].slice(
        0,
        2,
      );
      const { width, height } = screen.getBoundingClientRect();
      return {
        width,
        height,
        rowHeights: rows.map((row) => row.getBoundingClientRect().height),
        textWidths: rows.map((row) => {
          const text = document.createRange();
          text.selectNodeContents(row);
          return text.getBoundingClientRect().width;
        }),
      };
    });
  return { sizes, textWidths };
}

test(
  "each symbols font is loaded once one of its characters is on screen, and draws it",
  { tag: "@any-size" },
  async ({ page, sessions, terminal }) => {
    const asked = fontsAskedFor(page);
    const { sid } = await sessions.add();
    terminal.screen = "Plain words";
    await page.goto(`/#${sid}/control`);
    const screen = page.locator("#terminal-frame .xterm-rows");
    await expect(screen).toContainText("Plain words");
    expect(await fontStates(page)).toEqual({
      "Symbols Nerd Font Mono": "unloaded",
      "Symbols Nerd Font 2 Mono": "unloaded",
    });
    expect(asked).toEqual([]);

    terminal.send(`\r\n${SYMBOLS}`);
    await expect
      .poll(() => fontStates(page))
      .toEqual({
        "Symbols Nerd Font Mono": "loaded",
        "Symbols Nerd Font 2 Mono": "unloaded",
      });
    expect(asked).toEqual(["/symbols.ttf"]);

    terminal.send(`\r\n${OLDER_SYMBOLS}`);
    await expect
      .poll(() => fontStates(page))
      .toEqual({
        "Symbols Nerd Font Mono": "loaded",
        "Symbols Nerd Font 2 Mono": "loaded",
      });
    expect(asked).toEqual(["/symbols.ttf", "/symbols-v2.ttf"]);
    await expect
      .poll(() => pageFontsOfRow(page, 2))
      .toEqual({ [FIRST_FONT]: SYMBOLS.length });
    await expect
      .poll(() => pageFontsOfRow(page, 3))
      .toEqual({ [SECOND_FONT]: OLDER_SYMBOLS.length });
  },
);

test(
  "the symbols take one cell each and leave the terminal's grid as it is",
  { tag: "@any-size" },
  async ({ page, sessions, terminal }) => {
    const { sid } = await sessions.add();
    const letters = "x".repeat(OLDER_SYMBOLS.length);
    /* The cursor ends in a third row, as it would widen the text of its own. */
    terminal.screen = `${letters}\r\n${letters}\r\nend`;
    await page.goto(`/#${sid}/control`);
    const screen = page.locator("#terminal-frame .xterm-rows");
    await expect(screen).toContainText("end");
    await expect
      .poll(
        async () =>
          (await screen.locator("> div").count()) ===
          terminal.frames("fit").at(-1)?.rows,
        { message: "the terminal has the size asked for" },
      )
      .toBe(true);
    const before = await gridOf(page);

    terminal.send(`\x1b[2;1H${OLDER_SYMBOLS}\x1b[3;4H`);
    await expect
      .poll(() => pageFontsOfRow(page, 2))
      .toEqual({ [SECOND_FONT]: OLDER_SYMBOLS.length });

    const { sizes, textWidths } = await gridOf(page);
    expect(sizes).toEqual(before.sizes);
    const [lettersWidth, symbolsWidth] = textWidths;
    /* The browser may round the width of a glyph, by a quarter of a pixel at these sizes. */
    expect(Math.abs(symbolsWidth - lettersWidth)).toBeLessThan(
      OLDER_SYMBOLS.length / 4,
    );
  },
);
