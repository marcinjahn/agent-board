import type { Page } from "@playwright/test";

type VisibleArea = { height: number; top: number };

/**
 * Stands in for a phone's on-screen keyboard, which no headless browser has: it covers the bottom
 * of the page without resizing the window, and the browser may move the visible area down.
 */
export class PhoneKeyboard {
  readonly #page: Page;

  private constructor(page: Page) {
    this.#page = page;
  }

  /** To be called before the page is opened. */
  static async of(page: Page): Promise<PhoneKeyboard> {
    await page.addInitScript(() => {
      const area: { height: number | null; top: number } = {
        height: null,
        top: 0,
      };
      const viewport = window.visualViewport!;
      Object.defineProperties(viewport, {
        height: { get: () => area.height ?? window.innerHeight },
        offsetTop: { get: () => area.top },
      });
      window.addEventListener("test:visible-area", (event) => {
        Object.assign(area, (event as CustomEvent).detail);
        viewport.dispatchEvent(new Event("resize"));
        viewport.dispatchEvent(new Event("scroll"));
      });
    });
    return new PhoneKeyboard(page);
  }

  /** Leaves `height` pixels visible, `top` pixels below the page's top edge. */
  async leaves({ height, top }: VisibleArea): Promise<void> {
    await this.#report({ height, top });
  }

  /** Slides in or out by several reports, as a phone sends them. */
  async slides(steps: VisibleArea[], stepMs: number): Promise<void> {
    for (const step of steps) {
      await this.#report(step);
      await this.#page.clock.runFor(stepMs);
    }
  }

  async closes(): Promise<void> {
    await this.#report({ height: null, top: 0 });
  }

  async #report(area: { height: number | null; top: number }): Promise<void> {
    await this.#page.evaluate((detail) => {
      window.dispatchEvent(new CustomEvent("test:visible-area", { detail }));
    }, area);
  }
}
