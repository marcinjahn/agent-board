import type { Page } from "@playwright/test";

import { openPlace } from "./navigation";
import type { ScriptedTerminal } from "./support/scripted-terminal";
import { expect } from "./support/test";

const STEP_MS = 50;

/** Moves the page's clock, at about its real pace, until `probe` holds. */
export async function runUntil(
  page: Page,
  what: string,
  probe: () => boolean | Promise<boolean>,
): Promise<void> {
  await expect
    .poll(
      async () => {
        if (await probe()) return true;
        await page.clock.runFor(STEP_MS);
        return probe();
      },
      { message: what, intervals: [STEP_MS] },
    )
    .toBe(true);
}

/**
 * Gives the window a size and waits until the page has heard of it. The frames of a page with a
 * clock of its own do not tell that: they may pass before the event.
 */
export async function resizeWindowTo(
  page: Page,
  size: { width: number; height: number },
) {
  const before = page.viewportSize()!;
  /* The same size again sends no event. */
  if (size.width === before.width && size.height === before.height) return;
  /* The page listens before the size changes; a bare promise would be waited for here. */
  const listener = await page.evaluateHandle(() => ({
    heard: new Promise<void>((resolve) => {
      window.addEventListener("resize", () => resolve(), { once: true });
    }),
  }));
  await page.setViewportSize(size);
  await listener.evaluate(({ heard }) => heard);
  await listener.dispose();
}

/** Makes the window higher, or lower, as resizeWindowTo() does. */
export async function resizeWindow(page: Page, by: number) {
  const { width, height } = page.viewportSize()!;
  await resizeWindowTo(page, { width, height: height + by });
}

/**
 * Opens a session's Control view with the page's clock standing still, and moves the clock until
 * the terminal is on screen and has asked for its size. From then on time passes only by
 * `page.clock.runFor()`.
 */
export async function openControl(
  page: Page,
  terminal: ScriptedTerminal,
  sid: string,
): Promise<void> {
  const start = new Date("2026-03-04T10:00:00Z");
  await page.clock.install({ time: start });
  await page.clock.pauseAt(new Date(start.getTime() + 1000));
  await page.goto(`/#${sid}/control`);
  await terminal.connected();
  await runUntil(
    page,
    "the page asks for the terminal's size",
    () => terminal.frames("fit").length === 1,
  );
  await expect(page.locator("#control-state")).toHaveText("Connected");
}

/** What the terminal has on screen, a string for each row. */
export function terminalRows(page: Page): Promise<string[]> {
  return page
    .locator("#terminal-frame .xterm-rows > div")
    .evaluateAll((rows) =>
      rows.map((row) => (row.textContent ?? "").replaceAll("\u00a0", " ")),
    );
}

/** Moves the clock until the terminal's screen has `text`. */
export function terminalShows(page: Page, text: string): Promise<void> {
  return runUntil(page, `the terminal shows "${text}"`, async () =>
    (await terminalRows(page)).join("\n").includes(text),
  );
}

/** Whether the focus is in the terminal. */
export function terminalFocused(page: Page): Promise<boolean> {
  return page
    .locator("#terminal-frame")
    .evaluate((frame) => frame.contains(document.activeElement));
}

/** Leaves Control, by the places of a phone or by the terminal's own buttons at a desk. */
export async function leaveControl(page: Page, isMobile: boolean) {
  if (isMobile) await openPlace(page, "items");
  else await page.locator("#terminal-close").click();
  await expect(page.locator('.message-box[data-place="control"]')).toBeHidden();
}

export async function returnToControl(page: Page, isMobile: boolean) {
  if (isMobile) await openPlace(page, "control");
  else await page.locator("#terminal-open").click();
  await expect(
    page.locator('.message-box[data-place="control"]'),
  ).toBeVisible();
}
