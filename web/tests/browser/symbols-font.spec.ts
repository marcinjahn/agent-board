import type { Page } from "@playwright/test";

import { expect, test } from "./support/test";

/* Two of the characters status lines draw: a branch and the arrow between two fields. */
const SYMBOLS = "\ue0a0 \ue0b0";

function fontStates(page: Page): Promise<string[]> {
  return page.evaluate(() =>
    [...document.fonts]
      .filter(({ family }) => family.includes("Symbols Nerd Font Mono"))
      .map(({ status }) => status),
  );
}

test("the symbols font is loaded once one of its characters is on screen", async ({
  page,
  sessions,
  terminal,
}) => {
  const asked: string[] = [];
  page.on("request", (request) => {
    if (request.resourceType() === "font")
      asked.push(new URL(request.url()).pathname);
  });
  const { sid } = await sessions.add();
  terminal.screen = "Plain words";
  await page.goto(`/#${sid}/control`);
  const screen = page.locator("#terminal-frame .xterm-rows");
  await expect(screen).toContainText("Plain words");
  expect(await fontStates(page)).toEqual(["unloaded"]);
  expect(asked).toEqual([]);

  const answered = page.waitForResponse(/\/symbols\.ttf$/);
  terminal.send(`\r\n${SYMBOLS}`);

  expect((await answered).status()).toBe(200);
  await expect.poll(() => fontStates(page)).toEqual(["loaded"]);
  expect(asked).toEqual(["/symbols.ttf"]);
});
