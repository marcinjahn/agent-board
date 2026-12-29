import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { chromium } from "@playwright/test";

import {
  startBoard,
  ThrowawayRun,
} from "../../../../scripts/lib/throwaway-board.mjs";
import { boardBinary } from "./board-binary";
import { checkSuiteFont, fontConfiguration, suiteFont } from "./suite-font";

/**
 * Gives every browser of the run the font that BROWSER_SUITE_FONT names. The workers inherit the
 * environment set here, and their browsers inherit it from them. The font is checked here, where an
 * error ends the whole run, and again in each worker, which could have lost that environment.
 */
export default async function setUpFont(): Promise<void> {
  const font = suiteFont();
  if (!font) return;
  const binary = boardBinary();

  const directory = fs.mkdtempSync(
    path.join(os.tmpdir(), "browser-suite-font-"),
  );
  process.once("exit", () =>
    fs.rmSync(directory, { recursive: true, force: true }),
  );
  const file = path.join(directory, "fonts.conf");
  fs.writeFileSync(
    file,
    fontConfiguration(font, path.join(directory, "cache")),
  );
  process.env.FONTCONFIG_FILE = file;

  const run = new ThrowawayRun("browser-suite-font-check");
  try {
    const board = await startBoard(run, { binary });
    const browser = await chromium.launch();
    try {
      await checkSuiteFont(browser, board.address);
    } finally {
      await browser.close();
    }
  } finally {
    await run.end();
  }
  console.log(`The browser draws the page's text in ${font}.`);
}
