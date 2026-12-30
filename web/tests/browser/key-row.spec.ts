import { openControl, runUntil, terminalShows } from "./control-view";
import { expect, test } from "./support/test";

const ARROWS = [
  ["Left arrow", "D"],
  ["Up arrow", "A"],
  ["Down arrow", "B"],
  ["Right arrow", "C"],
];

test("each key of the row sends its bytes and leaves the focus where it is", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(!isMobile, "a desk has a keyboard and no row of keys");
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  const row = page.locator("#key-row");
  await page.locator('.message-box[data-place="control"] .message-text').tap();

  const press = async (name: string, bytes: string) => {
    const before = terminal.typed();
    await row.getByRole("button", { name, exact: true }).tap();
    await expect
      .poll(() => terminal.typed().slice(before.length), {
        message: `what ${name} sends`,
      })
      .toBe(bytes);
  };

  await press("Escape", "\x1b");
  await press("Shift-Tab", "\x1b[Z");
  for (const [name, letter] of ARROWS) await press(name, `\x1b[${letter}`);
  await press("Enter", "\r");
  await press("Control-C", "\x03");
  await expect(row.getByRole("button")).toHaveCount(8);
  await expect(
    page.locator('.message-box[data-place="control"] .message-text'),
  ).toBeFocused();

  await test.step("the arrows follow the mode a full-screen program asks for", async () => {
    terminal.send("\x1b[?1hFull screen");
    await terminalShows(page, "Full screen");
    for (const [name, letter] of ARROWS) await press(name, `\x1bO${letter}`);
  });

  await test.step("no key can be pressed without a connection", async () => {
    await terminal.close();
    await runUntil(page, "the keys are switched off", () =>
      row.getByRole("button", { name: "Enter", exact: true }).isDisabled(),
    );
  });
});

test("a desk has no row of keys", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(isMobile, "a phone has the row");
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  await expect(
    page.locator('.message-box[data-place="control"]'),
  ).toBeVisible();
  await expect(page.locator("#key-row")).toBeHidden();
});
