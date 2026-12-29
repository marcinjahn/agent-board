import type { Locator } from "@playwright/test";

import { menuButton, openSessionMenu, sessionMenu } from "./navigation";
import { openedSheet, openItem, rowOf } from "./overview";
import { openSettings, settingsSheet } from "./settings";
import { expect, test } from "./support/test";

/**
 * Closes the open sheet with Escape and opens it again with `opener`, or with the key of the
 * shortcuts, before the browser sends the `close` event of the first dialog. Both presses are made
 * in the page, because one from outside may come after that event. Returns once the page has handled
 * the event and has drawn.
 */
async function reopenAtOnce(sheet: Locator, opener: Locator | null) {
  return sheet.evaluate(
    async (element, opener) => {
      const dialog = element as HTMLDialogElement;
      const press = (key: string) =>
        document.dispatchEvent(new KeyboardEvent("keydown", { key }));
      const frame = () => new Promise(requestAnimationFrame);
      /* Its callback runs after the redraw that closes the dialog and before any event. */
      const closed = new Promise<boolean>((resolve) =>
        new MutationObserver((_, observer) => {
          observer.disconnect();
          resolve(!dialog.open);
        }).observe(dialog, { attributeFilter: ["open"] }),
      );
      /* Capturing, so that it comes before the page's own listener. */
      const openAtEvent = new Promise<boolean>((resolve) =>
        dialog.addEventListener("close", () => resolve(dialog.open), {
          capture: true,
          once: true,
        }),
      );

      press("Escape");
      const closedBetween = await closed;
      if (opener) (opener as HTMLElement).click();
      else press("?");
      const openAgain = await openAtEvent;
      await frame();
      await frame();
      return { closedBetween, openAgain };
    },
    opener && (await opener.elementHandle()),
  );
}

test("a sheet that is opened again right after it was closed stays open", async ({
  page,
  isMobile,
  sessions,
}) => {
  const { sid } = await sessions.add({
    items: {
      "opening-hours": { kind: "action", title: "Confirm the opening hours" },
    },
  });
  await page.goto(`/#${sid}`);

  const staysOpen = (name: string, sheet: Locator, opener: Locator | null) =>
    test.step(name, async () => {
      await expect(sheet).toBeVisible();
      expect
        .soft(await reopenAtOnce(sheet, opener), `${name}: the two presses`)
        .toEqual({ closedBetween: true, openAgain: true });
      expect
        .soft(await sheet.isVisible(), `${name}: in sight after the event`)
        .toBe(true);
      await page.keyboard.press("Escape");
      await expect(sheet).toBeHidden();
    });

  await openItem(page, "opening-hours");
  await staysOpen(
    "the opened row",
    openedSheet(page),
    rowOf(page, "opening-hours"),
  );

  /* The menu is a sheet on a phone alone, and the shortcuts are a desk's. */
  if (isMobile) {
    await openSessionMenu(page);
    await staysOpen("the session menu", sessionMenu(page), menuButton(page));
  } else {
    await page.keyboard.press("?");
    await staysOpen("the shortcuts", page.locator("#shortcuts"), null);
  }

  await openSettings(page, isMobile);
  await staysOpen(
    "the settings",
    settingsSheet(page),
    page.locator("#settings-open"),
  );
});
