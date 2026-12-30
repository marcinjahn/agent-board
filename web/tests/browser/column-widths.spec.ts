import type { Locator, Page } from "@playwright/test";

import { storedValue } from "./overview";
import { rectangleOf, scrollOf } from "./support/geometry";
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
    /* The column starts at its greatest default width, and is tried from there towards the narrow
       side. */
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

/* Windows with the Overview's width where the Control view has its least, 375 px. */
for (const { window, widest } of [
  { window: 1133, widest: 504 },
  { window: 1400, widest: 743 },
  { window: 2000, widest: 1343 },
])
  testOnKeptSession(
    `in a window of ${window} px the Overview is as wide as leaves the terminal 375 px and 80 columns, and no narrower than 380`,
    async ({ page, keptSession: { sid }, terminal }) => {
      await page.setViewportSize({ width: window, height: 900 });
      await page.goto(`/#${sid}`);
      await terminal.connected();
      const divider = page.locator("#divider");
      const overview = page.locator("#main-scroll");
      const control = page.locator("#control");
      const standard = await widthOf(overview);
      const expectWidest = async () => {
        await expect.poll(() => widthOf(overview)).toBeCloseTo(widest, 0);
        await expect.poll(() => widthOf(control)).toBeCloseTo(375, 0);
      };

      await drag(page, divider, window);
      await expectWidest();
      await expect(divider).toHaveAttribute(
        "aria-valuetext",
        /, terminal 80 columns$/,
      );
      await expect
        .poll(() => terminal.frames("fit").at(-1)?.cols, {
          message: "the columns the session is asked to take",
        })
        .toBe(80);
      await page.reload();
      await terminal.connected();
      await expectWidest();

      await drag(page, divider, -window);
      await expect.poll(() => widthOf(overview)).toBe(380);

      await divider.press("End");
      await expectWidest();
      await divider.press("Enter");
      await expect.poll(() => widthOf(overview)).toBeCloseTo(standard, 0);
      await divider.press("End");
      await expectWidest();
      await divider.dblclick();
      await expect.poll(() => widthOf(overview)).toBeCloseTo(standard, 0);
    },
  );

testOnKeptSession(
  "with the Control view at its least width, all of its bar is in sight and nothing scrolls sideways",
  async ({ page, keptSession: { sid }, terminal }) => {
    await page.setViewportSize({ width: 1400, height: 900 });
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const control = page.locator("#control");
    const bar = page.locator("#control-bar");
    const state = bar.locator("#control-state");

    await drag(page, page.locator("#divider"), 1400);

    await expect.poll(() => widthOf(control)).toBeCloseTo(375, 0);
    const { width, visibleWidth } = await scrollOf(control);
    expect(width).toBeLessThanOrEqual(visibleWidth);
    await expect(state).toHaveText("Connected");
    const said = await scrollOf(state);
    expect(said.width).toBeLessThanOrEqual(said.visibleWidth);
    const pane = await rectangleOf(control);
    const controls = await bar.locator("button:visible").all();
    expect(controls).not.toHaveLength(0);
    for (const part of [state, ...controls]) {
      const shown = await rectangleOf(part);
      expect(shown.left).toBeGreaterThanOrEqual(pane.left);
      expect(shown.right).toBeLessThanOrEqual(pane.right);
      expect(shown.top).toBeGreaterThanOrEqual(pane.top);
      expect(shown.bottom).toBeLessThanOrEqual(pane.bottom);
    }
  },
);

testOnKeptSession(
  "a split made in a wide window leaves every pane within its limits in a narrower one",
  async ({ page, keptSession: { sid }, terminal }) => {
    await page.setViewportSize({ width: 2000, height: 900 });
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const overview = page.locator("#main-scroll");

    await drag(page, page.locator("#divider"), 2000);
    await expect.poll(() => widthOf(overview)).toBeCloseTo(1343, 0);
    const stored = await storedValue(page, "agent-board.split");
    await page.setViewportSize({ width: 1133, height: 900 });

    await expect.poll(() => widthOf(overview)).toBeCloseTo(504, 0);
    expect(await widthOf(page.locator("#control"))).toBeCloseTo(375, 0);
    expect(await widthOf(page.locator("#sessions"))).toBe(236);
    const scrolled = await scrollOf(page.locator("html"));
    expect(scrolled.width).toBeLessThanOrEqual(scrolled.visibleWidth);
    expect(await storedValue(page, "agent-board.split")).toBe(stored);
  },
);

testOnKeptSession(
  "the Overview's content keeps a column of 680 px, in the middle of a wider pane",
  async ({ page, keptSession: { sid }, terminal }) => {
    await page.setViewportSize({ width: 2000, height: 900 });
    await page.goto(`/#${sid}`);
    const overview = page.locator("#main-scroll");
    const content = page.locator("#app");
    /* The pane's width, and the room at each side of its content, with a split that gives it
       `width` of the 1718 px the two views share. */
    const placedAt = async (width: number) => {
      await page.evaluate(
        (split) => localStorage.setItem("agent-board.split", split),
        (width / 1718).toFixed(4),
      );
      await page.reload();
      await terminal.connected();
      await expect.poll(() => widthOf(overview)).toBe(width);
      const pane = await rectangleOf(overview);
      const column = await rectangleOf(content);
      return [column.left - pane.left, pane.right - column.right];
    };
    await terminal.connected();
    const padding = await overview.evaluate((pane) =>
      parseFloat(getComputedStyle(pane).paddingLeft),
    );

    expect(await placedAt(1200)).toEqual([260, 260]);
    expect(await widthOf(content)).toBe(680);
    expect(await placedAt(500)).toEqual([padding, padding]);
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
