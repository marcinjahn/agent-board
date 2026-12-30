import { openPlace } from "./navigation";
import {
  listsScroller,
  rowOf,
  scrollRowTo,
  shelves,
  storedValue,
} from "./overview";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

test.describe("at the desk", () => {
  test.skip(({ isMobile }) => isMobile, "a phone shows one view at a time");

  test("the Control view closes to a rail and opens again", async ({
    page,
    sessions,
    terminal,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const wrap = page.locator(".wrap");
    const control = page.locator("#control");
    const rail = page.locator("#terminal-rail");
    await expect(wrap).toHaveAttribute("data-view", "both");
    await expect(rail).toBeHidden();
    expect(await storedValue(page, "agent-board.terminal")).toBeNull();
    await page
      .locator('.message-box[data-place="control"] .message-text')
      .fill("Ask the supplier once more");

    await page.locator("#terminal-close").click();

    await expect(wrap).toHaveAttribute("data-view", "overview");
    await expect(control).toBeHidden();
    await expect(page.locator("#divider")).toBeHidden();
    await expect(rail).toBeVisible();
    await expect(page.locator("#terminal-open")).toBeFocused();
    const { left, right } = await rectangleOf(rail);
    expect(right, "the rail stands at the right edge").toBeGreaterThan(1350);
    expect(
      (await rectangleOf(page.locator("#main-scroll"))).right,
      "the lists take the room up to the rail",
    ).toBeLessThanOrEqual(left + 1);
    expect(await storedValue(page, "agent-board.terminal")).toBe("closed");

    await page.locator("#terminal-open").click();

    await expect(wrap).toHaveAttribute("data-view", "both");
    await expect(control).toBeVisible();
    await expect(rail).toBeHidden();
    await expect(page.locator("#terminal-close")).toBeFocused();
    await expect(
      page.locator('.message-box[data-place="control"] .message-text'),
    ).toHaveValue("Ask the supplier once more");
    expect(await storedValue(page, "agent-board.terminal")).toBeNull();
    expect(terminal.typed(), "nothing is typed into the session").toBe("");
  });

  test("a closed Control view is closed after a reload", async ({
    page,
    sessions,
    terminal,
  }) => {
    const { sid } = await sessions.add();
    await page.goto(`/#${sid}`);
    await terminal.connected();
    await page.locator("#terminal-close").click();
    await expect(page.locator("#terminal-rail")).toBeVisible();
    const connections = terminal.asked.length;

    await page.reload();

    await expect(page.locator("#terminal-rail")).toBeVisible();
    await expect(page.locator("#control")).toBeHidden();
    expect(terminal.asked, "no terminal is connected").toHaveLength(
      connections,
    );
  });

  test("the row being read stays in place when the Control view closes and opens", async ({
    page,
    sessions,
    terminal,
  }) => {
    const { sid } = await sessions.add({ items: shelves(40) });
    await page.goto(`/#${sid}`);
    await terminal.connected();
    await page.addStyleTag({ content: "* { overflow-anchor: none }" });
    const read = rowOf(page, "shelf-10");
    await scrollRowTo(listsScroller(page, "desk"), read, 0);
    const { top } = await rectangleOf(read);

    await page.locator("#terminal-close").click();
    await expect(page.locator("#terminal-rail")).toBeVisible();
    await expect
      .poll(async () => Math.abs((await rectangleOf(read)).top - top))
      .toBeLessThanOrEqual(1);

    await page.locator("#terminal-open").click();
    await expect(page.locator("#control")).toBeVisible();
    await expect
      .poll(async () => Math.abs((await rectangleOf(read)).top - top))
      .toBeLessThanOrEqual(1);
  });
});

test("on a phone the lists are where they were left after a look at the Control view", async ({
  page,
  sessions,
  terminal,
}, testInfo) => {
  test.skip(testInfo.project.name !== "phone", "the desk shows both views");
  const { sid } = await sessions.add({ items: shelves() });
  await page.goto(`/#${sid}`);
  const read = rowOf(page, "shelf-10");
  await scrollRowTo(listsScroller(page, "phone"), read, 250);
  const { top } = await rectangleOf(read);

  await openPlace(page, "control");
  await terminal.connected();
  await expect(page.locator(".wrap")).toHaveAttribute("data-view", "control");
  await expect(read).toBeHidden();

  await openPlace(page, "items");
  await expect(page.locator(".wrap")).toHaveAttribute("data-view", "overview");
  await expect
    .poll(async () => Math.abs((await rectangleOf(read)).top - top))
    .toBeLessThanOrEqual(1);
});
