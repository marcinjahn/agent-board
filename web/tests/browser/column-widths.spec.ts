import type { Locator, Page } from "@playwright/test";

import { storedValue } from "./overview";
import { rectangleOf } from "./support/geometry";
import { expect, test, testOnKeptSession } from "./support/test";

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
    /* In this window the column starts as wide as it gets, so it can only be made narrower. */
    widens: false,
  },
  {
    name: "the sessions list's handle",
    handle: "#sessions-handle",
    column: "#sessions",
    key: "agent-board.sessions",
    stored: /^\d{3}$/,
    widens: true,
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

for (const { name, handle: id, column: of, key, stored, widens } of HANDLES) {
  /* The way to drag, and the arrows, from the width the column starts at. */
  const step = widens ? 1 : -1;
  const [out, back] = widens
    ? ["ArrowRight", "ArrowLeft"]
    : ["ArrowLeft", "ArrowRight"];

  testOnKeptSession(
    `${name} is dragged, and the width is there after a reload`,
    async ({ page, keptSession: { sid }, terminal }) => {
      await page.goto(`/#${sid}`);
      await terminal.connected();
      const handle = page.locator(id);
      const column = page.locator(of);
      const standard = await widthOf(column);
      expect(await storedValue(page, key)).toBeNull();

      await drag(page, handle, step * 40);

      const dragged = standard + step * 40;
      await expect.poll(() => widthOf(column)).toBeCloseTo(dragged, 0);
      expect(await storedValue(page, key)).toMatch(stored);
      await page.reload();
      await expect(handle).toBeVisible();
      await expect.poll(() => widthOf(column)).toBeCloseTo(dragged, 0);

      await handle.dblclick();

      await expect.poll(() => widthOf(column)).toBeCloseTo(standard, 0);
      expect(await storedValue(page, key)).toBeNull();
    },
  );

  testOnKeptSession(
    `${name} is moved with the keys, within its limits`,
    async ({ page, keptSession: { sid }, terminal }) => {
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

      await press(out, standard + step * 16);
      await press(`Shift+${out}`, standard + step * 96);
      await press(back, standard + step * 80);
      await press(`Shift+${back}`, standard);
      await press(out, standard + step * 16);
      await page.clock.runFor(KEYS_END_MS);
      expect(await storedValue(page, key)).toMatch(stored);

      await handle.press("End");
      await expect(handle).toHaveAttribute(
        "aria-valuenow",
        (await handle.getAttribute("aria-valuemax"))!,
      );
      const most = await widthOf(column);
      await press("ArrowRight", most);
      /* The narrowest is no column's starting width, so a reload shows what was stored. */
      await handle.press("Home");
      await expect(handle).toHaveAttribute(
        "aria-valuenow",
        (await handle.getAttribute("aria-valuemin"))!,
      );
      const least = await widthOf(column);
      await press("ArrowLeft", least);
      await page.clock.runFor(KEYS_END_MS);
      await page.reload();
      await expect(handle).toBeVisible();
      await expect.poll(() => widthOf(column)).toBeCloseTo(least, 0);

      await press("Enter", standard);
      await page.clock.runFor(KEYS_END_MS);
      expect(await storedValue(page, key)).toBeNull();
    },
  );
}

testOnKeptSession(
  "the divider keeps the Overview between 380 and 500 px, 560 in a roomy window, and the terminal at 80 columns",
  async ({ page, keptSession: { sid }, terminal }) => {
    await page.setViewportSize({ width: 1133, height: 900 });
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const divider = page.locator("#divider");
    const overview = page.locator("#main-scroll");

    await drag(page, divider, 900);
    await expect.poll(() => widthOf(overview)).toBe(500);
    expect(await widthOf(page.locator("#control"))).toBeGreaterThanOrEqual(375);
    await expect(divider).toHaveAttribute(
      "aria-valuetext",
      /, terminal 80 columns$/,
    );
    await expect
      .poll(() => terminal.frames("fit").at(-1)?.cols, {
        message: "the columns the session is asked to take",
      })
      .toBe(80);

    await drag(page, divider, -900);
    await expect.poll(() => widthOf(overview)).toBe(380);

    await page.setViewportSize({ width: 1800, height: 900 });
    await drag(page, divider, 900);
    await expect.poll(() => widthOf(overview)).toBe(560);
  },
);

testOnKeptSession(
  "the sessions list is dragged no narrower than 184 px and leaves the views their room",
  async ({ page, keptSession: { sid }, terminal }) => {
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

    await page.setViewportSize({ width: 1050, height: 900 });
    await expect.poll(() => widthOf(list)).toBeLessThan(360);
    await expect(page.locator("#divider")).toBeVisible();
    expect(
      await storedValue(page, "agent-board.sessions"),
      "a narrower window rewrites no stored width",
    ).toBe("360");
  },
);
