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

/** Resizes the window and waits until the page, whose clock stands still, has heard of it. */
export async function resizeWindow(page: Page, by: number) {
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
  await expect(
    page.locator('.message-box[data-place="control"] .message-send'),
  ).toBeEnabled();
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
