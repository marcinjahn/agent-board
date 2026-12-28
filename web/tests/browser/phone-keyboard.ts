import type { Page } from "@playwright/test";

type VisibleArea = { height: number; top: number };

/* `height` is null for the whole height of the window. */
type Area = { height: number | null; top: number };

const WHOLE: Area = { height: null, top: 0 };

/* `reported` comes with the browser's events, `silent` after it and without any. */
type Change = { reported?: Area; silent?: Area };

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
        const { reported, silent } = (event as CustomEvent<Change>).detail;
        if (reported) {
          Object.assign(area, reported);
          viewport.dispatchEvent(new Event("resize"));
          viewport.dispatchEvent(new Event("scroll"));
        }
        if (silent) Object.assign(area, silent);
      });
    });
    return new PhoneKeyboard(page);
  }

  /** Leaves `height` pixels visible, `top` pixels below the page's top edge. */
  async leaves({ height, top }: VisibleArea): Promise<void> {
    await this.#change({ reported: { height, top } });
  }

  /** Reports `early`, and leaves `area` right after that without any event. */
  async leavesLate(early: VisibleArea, area: VisibleArea): Promise<void> {
    await this.#change({ reported: early, silent: area });
  }

  /** Slides in or out by several reports, as a phone sends them. */
  async slides(steps: VisibleArea[], stepMs: number): Promise<void> {
    for (const step of steps) {
      await this.leaves(step);
      await this.#page.clock.runFor(stepMs);
    }
  }

  async closes(): Promise<void> {
    await this.#change({ reported: WHOLE });
  }

  /** Closes without any event. */
  async closesSilently(): Promise<void> {
    await this.#change({ silent: WHOLE });
  }

  async #change(change: Change): Promise<void> {
    await this.#page.evaluate((detail) => {
      window.dispatchEvent(new CustomEvent("test:visible-area", { detail }));
    }, change);
  }
}
