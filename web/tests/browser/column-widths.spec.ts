import type { Locator, Page } from "@playwright/test";

import { openControl, runUntil } from "./control-view";
import { storedValue } from "./overview";
import { rectangleOf, scrollOf } from "./support/geometry";
import type { ScriptedTerminal } from "./support/scripted-terminal";
import {
  columnsThatFit,
  drawnTerminal,
  terminalMeasures,
} from "./support/terminal-columns";
import { expect, test, testOnKeptSession } from "./support/test";

test.skip(({ isMobile }) => isMobile, "a phone has no columns");

/* Wide enough for both handles to have room on either side. */
test.use({ viewport: { width: 1800, height: 900 } });

/* How long after the last key is let go the width counts as chosen. */
const KEYS_END_MS = 250;

/* Past every settle time of the page. */
const SETTLED_MS = 1500;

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

/* The terminal draws `columns` at its own text size, and within its frame. */
async function expectUnscaled(page: Page, columns: number): Promise<void> {
  const { cell } = await terminalMeasures(page);
  await expect
    .poll(async () => {
      const { shown } = await drawnTerminal(page);
      return Math.abs(shown - columns * cell);
    })
    .toBeLessThanOrEqual(1);
  expect((await drawnTerminal(page)).past).toBeLessThanOrEqual(0.5);
}

/* Takes hold of the divider and moves it by `distance`, without letting go. */
async function hold(page: Page, distance: number) {
  const { left, top, width, height } = await rectangleOf(
    page.locator("#divider"),
  );
  const x = left + width / 2;
  const y = top + height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + distance / 2, y);
  await page.mouse.move(x + distance, y);
}

/* The size asked for next, after `count` of them, and none after it. */
async function nextAsked(
  page: Page,
  terminal: ScriptedTerminal,
  count: number,
): Promise<number> {
  await runUntil(
    page,
    "the page asks for the terminal's size",
    () => terminal.frames("fit").length > count,
  );
  await page.clock.runFor(SETTLED_MS);
  expect(terminal.frames("fit")).toHaveLength(count + 1);
  return Number(terminal.frames("fit").at(-1)!.cols);
}

testOnKeptSession(
  "dragged to 375 px and back, the session is asked for a size once on each letting go, for the columns that fit, and not while the divider is held",
  async ({ page, keptSession: { sid }, terminal }) => {
    await page.setViewportSize({ width: 1400, height: 900 });
    await openControl(page, terminal, sid);

    await hold(page, 1400);
    await page.clock.runFor(SETTLED_MS);
    expect(terminal.frames("fit")).toHaveLength(1);
    await page.mouse.up();

    const narrow = await nextAsked(page, terminal, 1);
    expect(await widthOf(page.locator("#control"))).toBeCloseTo(375, 0);
    expect(narrow).toBe(await columnsThatFit(page));
    expect(narrow).toBeLessThan(80);

    await hold(page, -1400);
    await page.clock.runFor(SETTLED_MS);
    expect(terminal.frames("fit")).toHaveLength(2);
    await page.mouse.up();

    const wide = await nextAsked(page, terminal, 2);
    expect(wide).toBe(await columnsThatFit(page));
    expect(wide).toBeGreaterThanOrEqual(80);
  },
);

testOnKeptSession(
  "held at the narrow end the divider scales the session's columns into the pane, as before, and letting go draws the columns that fit at their own size",
  async ({ page, keptSession: { sid }, terminal }) => {
    await page.setViewportSize({ width: 1400, height: 900 });
    await openControl(page, terminal, sid);
    const before = Number(terminal.frames("fit")[0].cols);
    const { cell } = await terminalMeasures(page);

    await hold(page, 1400);
    await runUntil(page, "the terminal is scaled", async () => {
      const { own, shown } = await drawnTerminal(page);
      return shown < own - 1;
    });
    await page.clock.runFor(SETTLED_MS);
    const held = await drawnTerminal(page);
    expect(Math.round(held.own / cell)).toBe(before);
    expect(held.past).toBeLessThanOrEqual(0.5);
    expect(terminal.frames("fit")).toHaveLength(1);
    await page.mouse.up();

    const columns = await nextAsked(page, terminal, 1);
    expect(columns).toBeLessThan(before);
    await expectUnscaled(page, columns);
  },
);

testOnKeptSession(
  "moved to the narrow end with End, the session is asked for the columns of 375 px a quarter of a second after the key",
  async ({ page, keptSession: { sid }, terminal }) => {
    await page.setViewportSize({ width: 1400, height: 900 });
    await openControl(page, terminal, sid);

    await page.locator("#divider").press("End");
    await page.clock.runFor(KEYS_END_MS - 1);
    expect(terminal.frames("fit")).toHaveLength(1);
    await page.clock.runFor(1);
    await expect.poll(() => terminal.frames("fit")).toHaveLength(2);
    await page.clock.runFor(SETTLED_MS);
    expect(terminal.frames("fit")).toHaveLength(2);

    expect(await widthOf(page.locator("#control"))).toBeCloseTo(375, 0);
    const columns = await columnsThatFit(page);
    expect(columns).toBeLessThan(80);
    expect(terminal.frames("fit")[1].cols).toBe(columns);
  },
);

testOnKeptSession(
  "with a larger terminal text, a pane of 375 px has 40 columns, scaled down and whole",
  async ({ page, keptSession: { sid }, terminal }) => {
    await page.addInitScript(() => {
      document.addEventListener("DOMContentLoaded", () => {
        document.documentElement.style.setProperty("--term-size", "16px");
      });
    });
    await page.setViewportSize({ width: 1400, height: 900 });
    await openControl(page, terminal, sid);
    const divider = page.locator("#divider");

    await drag(page, divider, 1400);

    expect(await nextAsked(page, terminal, 1)).toBe(40);
    expect(await widthOf(page.locator("#control"))).toBeCloseTo(375, 0);
    expect(await columnsThatFit(page)).toBeLessThan(40);
    await expect(divider).toHaveAttribute(
      "aria-valuetext",
      /, terminal 40 columns$/,
    );
    const { cell, room } = await terminalMeasures(page);
    const { own, shown, past } = await drawnTerminal(page);
    expect(Math.round(own / cell)).toBe(40);
    expect(shown).toBeLessThan(own);
    expect(shown).toBeCloseTo(room, 0);
    expect(past).toBeLessThanOrEqual(0.5);
    /* The frame's own scroll width counts the terminal's layout before it is scaled. The frame
       clips that, so what matters is that it has not been scrolled to it. */
    const frame = page.locator("#terminal-frame");
    expect(await frame.evaluate((element) => element.scrollLeft)).toBe(0);
    for (const part of ["#control", "html"]) {
      const { width, visibleWidth } = await scrollOf(page.locator(part));
      expect(width, part).toBeLessThanOrEqual(visibleWidth);
    }
  },
);

/* Windows with the Overview's width where the Control view has its least, 375 px. */
for (const { window, widest } of [
  { window: 1133, widest: 504 },
  { window: 1400, widest: 743 },
  { window: 2000, widest: 1343 },
])
  testOnKeptSession(
    `in a window of ${window} px the Overview is as wide as leaves the terminal 375 px, in the columns that fit them at its own text size, and no narrower than 380`,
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
      const columns = await columnsThatFit(page);
      expect(columns).toBeGreaterThanOrEqual(40);
      expect(columns).toBeLessThan(80);
      await expect(divider).toHaveAttribute(
        "aria-valuetext",
        new RegExp(`, terminal ${columns} columns$`),
      );
      await expect
        .poll(() => terminal.frames("fit").at(-1)?.cols, {
          message: "the columns the session is asked to take",
        })
        .toBe(columns);
      await expectUnscaled(page, columns);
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
