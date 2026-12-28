import { itemRows, sessionName } from "./overview";
import { expect, test } from "./support/test";

test("the page shows a session and its items", async ({
  page,
  sessions,
}, testInfo) => {
  const { sid, title } = await sessions.add({
    turn: { state: "stopped", minutes: 4 },
    items: {
      "loan-period": {
        kind: "decision",
        title: "How long may a member keep a borrowed book?",
        options: [{ label: "Three weeks" }, { label: "Four weeks" }],
        order: 1,
      },
      "shelf-codes": {
        kind: "action",
        title: "Apply the new shelf codes to the catalogue",
        order: 2,
      },
    },
  });

  await page.goto(`/#${sid}`);

  await expect(page.locator(".wrap")).toHaveAttribute(
    "data-arrangement",
    testInfo.project.name,
  );
  await expect(sessionName(page, testInfo.project.name)).toContainText(title);
  const rows = itemRows(page);
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0)).toBeVisible();
  await expect(rows.nth(0)).toContainText(
    "How long may a member keep a borrowed book?",
  );
  await expect(rows.nth(1)).toContainText(
    "Apply the new shelf codes to the catalogue",
  );
});

test(
  "the page shows what the session's terminal sends",
  { tag: "@any-size" },
  async ({ page, sessions, terminal }) => {
    const { sid } = await sessions.add();
    terminal.screen = "Looking at how loans are stored";

    await page.goto(`/#${sid}/control`);

    const screen = page.locator("#terminal-frame .xterm-rows");
    await expect(screen).toContainText("Looking at how loans are stored");
    terminal.send("\r\nDone");
    await expect(screen).toContainText("Done");
    expect(terminal.asked).toEqual([sid]);
  },
);
