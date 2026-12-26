import type { Locator, Page } from "@playwright/test";

import { storedValue } from "./decisions-view";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

test.skip(({ isMobile }) => isMobile, "a phone has no columns");

/* Wide enough for both handles to have room on either side. */
test.use({ viewport: { width: 1800, height: 900 } });

/* How long after the last key is let go the width counts as chosen. */
const KEYS_END_MS = 250;

const HANDLES = [
  {
    name: "the divider",
    handle: "#divider",
    column: "#main-scroll",
    key: "agent-board.split",
    /* What is stored for a width is a share of the two views. */
    stored: /^0\.\d{4}$/,
  },
  {
    name: "the sessions list's handle",
    handle: "#sessions-handle",
    column: "#sessions",
    key: "agent-board.sessions",
    stored: /^\d{3}$/,
  },
];

async function widthOf(column: Locator): Promise<number> {
  return (await rectangleOf(column)).width;
}

async function drag(page: Page, handle: Locator, distance: number) {
  const { left, top, width, height } = await rectangleOf(handle);
  const x = left + width / 2;
  const y = top + height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + distance / 2, y);
  await page.mouse.move(x + distance, y);
  await page.mouse.up();
}

for (const { name, handle: id, column: of, key, stored } of HANDLES) {
  test(`${name} is dragged, and the width is there after a reload`, async ({
    page,
    sessions,
    terminal,
  }) => {
    const { sid } = await sessions.add();
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const handle = page.locator(id);
    const column = page.locator(of);
    const standard = await widthOf(column);
    expect(await storedValue(page, key)).toBeNull();

    await drag(page, handle, 40);

    await expect.poll(() => widthOf(column)).toBeCloseTo(standard + 40, 0);
    expect(await storedValue(page, key)).toMatch(stored);
    await page.reload();
    await expect(handle).toBeVisible();
    await expect.poll(() => widthOf(column)).toBeCloseTo(standard + 40, 0);

    await handle.dblclick();

    await expect.poll(() => widthOf(column)).toBeCloseTo(standard, 0);
    expect(await storedValue(page, key)).toBeNull();
  });

  test(`${name} is moved with the keys, within its limits`, async ({
    page,
    sessions,
    terminal,
  }) => {
    const { sid } = await sessions.add();
    await page.clock.install();
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const handle = page.locator(id);
    const column = page.locator(of);
    const standard = await widthOf(column);
    const press = async (keys: string, width: number) => {
      await handle.press(keys);
      await expect
        .poll(() => widthOf(column), { message: `the width after ${keys}` })
        .toBeCloseTo(width, 0);
    };

    await press("ArrowRight", standard + 16);
    await press("Shift+ArrowRight", standard + 96);
    await press("ArrowLeft", standard + 80);
    await press("Shift+ArrowLeft", standard);
    await press("ArrowRight", standard + 16);
    await page.clock.runFor(KEYS_END_MS);
    expect(await storedValue(page, key)).toMatch(stored);

    await handle.press("Home");
    await expect(handle).toHaveAttribute(
      "aria-valuenow",
      (await handle.getAttribute("aria-valuemin"))!,
    );
    const least = await widthOf(column);
    await press("ArrowLeft", least);
    await handle.press("End");
    await expect(handle).toHaveAttribute(
      "aria-valuenow",
      (await handle.getAttribute("aria-valuemax"))!,
    );
    const most = await widthOf(column);
    await press("ArrowRight", most);
    await page.clock.runFor(KEYS_END_MS);
    await page.reload();
    await expect(handle).toBeVisible();
    await expect.poll(() => widthOf(column)).toBeCloseTo(most, 0);

    await press("Enter", standard);
    await page.clock.runFor(KEYS_END_MS);
    expect(await storedValue(page, key)).toBeNull();
  });
}

test("the divider leaves the Decisions view 400 px and the terminal 80 columns", async ({
  page,
  sessions,
  terminal,
}) => {
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  await terminal.connected();
  const divider = page.locator("#divider");

  await drag(page, divider, -900);
  await expect.poll(() => widthOf(page.locator("#main-scroll"))).toBe(400);

  await drag(page, divider, 900);
  await expect(divider).toHaveAttribute(
    "aria-valuetext",
    /, terminal 80 columns$/,
  );
  await expect
    .poll(() => terminal.frames("fit").at(-1)?.cols, {
      message: "the columns the session is asked to take",
    })
    .toBe(80);
});

test("the sessions list is dragged no narrower than 184 px and leaves the views their room", async ({
  page,
  sessions,
  terminal,
}) => {
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  await terminal.connected();
  const handle = page.locator("#sessions-handle");
  const list = page.locator("#sessions");

  await drag(page, handle, -300);
  await expect.poll(() => widthOf(list)).toBe(184);
  expect(await storedValue(page, "agent-board.sessions")).toBe("184");

  await drag(page, handle, 600);
  await expect.poll(() => widthOf(list)).toBe(360);
  expect(await storedValue(page, "agent-board.sessions")).toBe("360");

  await page.setViewportSize({ width: 1280, height: 900 });
  await expect.poll(() => widthOf(list)).toBeLessThan(360);
  await expect(page.locator("#divider")).toBeVisible();
  expect(
    await storedValue(page, "agent-board.sessions"),
    "a narrower window rewrites no stored width",
  ).toBe("360");
});
