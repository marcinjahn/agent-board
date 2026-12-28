import type { Page } from "@playwright/test";

import { leaveControl, terminalFocused } from "./control-view";
import { itemRows, openedSheet, openItem, poll } from "./overview";
import { expect, test } from "./support/test";

/** Keeps what the page copies inside the page, away from the machine's clipboard. */
async function standInForClipboard(
  page: Page,
): Promise<() => Promise<string[]>> {
  await page.addInitScript(() => {
    const copied: string[] = [];
    Object.assign(window, { copied });
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: async (text: string) => {
          copied.push(text);
        },
      },
    });
  });
  return () =>
    page.evaluate(() => (window as unknown as { copied: string[] }).copied);
}

test(
  "an item's id is copied from the head of its sheet, and its control says so for a moment",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const copied = await standInForClipboard(page);
    const { sid } = await sessions.add({
      items: {
        "shelf-labels": {
          kind: "action",
          title: "Label the shelves",
          why: "The new labels are printed.",
        },
      },
    });
    await page.clock.install();
    await page.goto(`/#${sid}`);

    const sheet = await openItem(page, "shelf-labels");
    const control = sheet.getByRole("button", {
      name: /^(Copy this item's id|Copied$)/,
    });
    const idle = "Copy this item's id, to name it to its session";
    await expect(control).toHaveText("shelf-labels");
    await expect(control).toHaveAccessibleName(idle);

    await control.click();
    await expect(control).toHaveText("Copied");
    await expect(control).toHaveAccessibleName("Copied");
    expect(await copied()).toEqual(["shelf-labels"]);

    await poll(page);
    await expect(control).toHaveText("shelf-labels");
    await expect(control).toHaveAccessibleName(idle);
  },
);

test("what a session asks in its terminal leads to the Control view, by its sheet and by Space", async ({
  page,
  isMobile,
  board,
  sessions,
}) => {
  const { sid } = await sessions.add({
    turn: { state: "working", minutes: 1, description: "Sorting the returns" },
  });
  await board.request(`api/sessions/${sid}/events`, {
    name: sid,
    event: "PermissionRequest",
    at: new Date().toISOString(),
    tool: "Bash",
    description: "Count the returned books",
    callId: "call-1",
  });
  await page.goto(`/#${sid}`);
  const row = itemRows(page).filter({
    hasText: "Bash wants to run: Count the returned books",
  });
  const sheet = openedSheet(page);
  const message = page.locator("#message-box");

  /* A desk starts with the terminal beside the lists, where the button would show nothing new. */
  if (!isMobile) await leaveControl(page, isMobile);
  await expect(message).toBeHidden();
  await expect(row).toContainText("Waits in the terminal");

  const expectControl = async () => {
    await expect(message).toBeVisible();
    await expect(sheet).toBeHidden();
    await expect(page).toHaveURL(new RegExp(`#${sid}/control$`));
    if (!isMobile) await expect.poll(() => terminalFocused(page)).toBe(true);
  };

  await row.click();
  await sheet.getByRole("button", { name: "Open Control view" }).click();
  await expectControl();

  await leaveControl(page, isMobile);
  await page.keyboard.press("j");
  await expect(row).toBeFocused();
  await page.keyboard.press("Space");
  await expectControl();
});
