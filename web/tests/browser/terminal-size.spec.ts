import type { Page } from "@playwright/test";

import { openControl, runUntil } from "./control-view";
import { rectangleOf } from "./support/geometry";
import type { ScriptedTerminal } from "./support/scripted-terminal";
import { expect, test } from "./support/test";

/* Past every settle time of the page. */
const SETTLED_MS = 1500;

function fitsReach(page: Page, terminal: ScriptedTerminal, count: number) {
  return runUntil(
    page,
    `the page asks for a size, ${count} times in all`,
    () => terminal.frames("fit").length >= count,
  );
}

/** Resizes the window and waits until the page, whose clock stands still, has heard of it. */
async function resizeWindow(page: Page, by: number) {
  const { width, height } = page.viewportSize()!;
  const heard = page.evaluate(
    () =>
      new Promise<void>((resolve) => {
        window.addEventListener("resize", () => resolve(), { once: true });
      }),
  );
  await page.setViewportSize({ width, height: height + by });
  await heard;
}

test("the page takes the terminal's size, leaves it to another viewer, and takes it back on use", async ({
  page,
  sessions,
  terminal,
}) => {
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  const frame = page.locator("#terminal-frame");
  const rows = frame.locator(".xterm-rows > div");
  await runUntil(
    page,
    "the terminal has the size asked for",
    async () => (await rows.count()) === terminal.frames("fit")[0].rows,
  );

  await test.step("another viewer's size is shown whole and not disputed", async () => {
    terminal.tell({ type: "size", cols: 200, rows: 20 });
    terminal.tell({ type: "responder", responder: false });
    await runUntil(
      page,
      "the terminal has the other viewer's size",
      async () => (await rows.count()) === 20,
    );
    await resizeWindow(page, -100);
    await page.clock.runFor(SETTLED_MS);
    expect(terminal.frames("fit")).toHaveLength(1);
    const { width } = await rectangleOf(frame);
    const screen = await rectangleOf(frame.locator(".xterm-screen"));
    expect(screen.width).toBeLessThanOrEqual(width + 1);
  });

  await test.step("a click in the terminal takes the size back, by one request", async () => {
    await frame.click();
    await fitsReach(page, terminal, 2);
    terminal.tell({ type: "responder", responder: true });
    await page.clock.runFor(SETTLED_MS);
    expect(terminal.frames("fit")).toHaveLength(2);
    await expect(rows).toHaveCount(terminal.frames("fit")[1].rows as number);
  });
});

test("a window left for a moment keeps the size, and one left for longer gives it up", async ({
  page,
  sessions,
  terminal,
}) => {
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  const window = (type: "blur" | "focus") =>
    page.evaluate((name) => self.dispatchEvent(new Event(name)), type);

  await window("blur");
  await page.clock.runFor(999);
  await window("focus");
  await page.clock.runFor(SETTLED_MS);
  expect(terminal.frames("release")).toHaveLength(0);
  expect(terminal.frames("fit")).toHaveLength(1);

  await window("blur");
  await page.clock.runFor(1000);
  await expect.poll(() => terminal.frames("release")).toHaveLength(1);

  await window("focus");
  await fitsReach(page, terminal, 2);
  await page.clock.runFor(SETTLED_MS);
  expect(terminal.frames("fit")).toHaveLength(2);
});

test("a window resized in several steps asks for one new size", async ({
  page,
  sessions,
  terminal,
}) => {
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  for (const by of [-40, -40, -40]) {
    await resizeWindow(page, by);
    await page.clock.runFor(100);
  }
  await fitsReach(page, terminal, 2);
  await page.clock.runFor(SETTLED_MS);
  const fits = terminal.frames("fit");
  expect(fits).toHaveLength(2);
  expect(fits[1].rows).toBeLessThan(fits[0].rows as number);
});

test("an adjustment of the divider asks for one new size when it is over", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(isMobile, "a phone shows one view at a time and has no divider");
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  const divider = page.locator("#divider");
  const { left, top, width, height } = await rectangleOf(divider);
  const x = left + width / 2;
  const y = top + height / 2;
  const [before] = terminal.frames("fit");

  await test.step("dragged by the mouse", async () => {
    await page.mouse.move(x, y);
    await page.mouse.down();
    for (const by of [20, 40, 60]) {
      await page.mouse.move(x - by, y);
      await page.clock.runFor(SETTLED_MS);
    }
    expect((await rectangleOf(divider)).left).toBeCloseTo(left - 60, 0);
    expect(terminal.frames("fit")).toHaveLength(1);
    await page.mouse.up();
    await fitsReach(page, terminal, 2);
    await page.clock.runFor(SETTLED_MS);
    const fits = terminal.frames("fit");
    expect(fits).toHaveLength(2);
    expect(fits[1].cols).toBeGreaterThan(before.cols as number);
  });

  await test.step("moved by several keys", async () => {
    await divider.focus();
    for (let press = 0; press < 4; press += 1) {
      await page.keyboard.press("ArrowRight");
      await page.clock.runFor(100);
    }
    expect(terminal.frames("fit")).toHaveLength(2);
    await fitsReach(page, terminal, 3);
    await page.clock.runFor(SETTLED_MS);
    expect(terminal.frames("fit")).toHaveLength(3);
  });

  const stored = await page.evaluate(() =>
    localStorage.getItem("agent-board.split"),
  );
  expect(Number(stored)).toBeGreaterThan(0);
  expect(Number(stored)).toBeLessThan(1);
});
