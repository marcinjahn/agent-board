import type { Locator, Page } from "@playwright/test";

type VisibleArea = { height: number; top: number };

/* `height` is null for the whole height of the window. */
type Area = { height: number | null; top: number };

const WHOLE: Area = { height: null, top: 0 };

type BrowserEvent = "resize" | "scroll";

/* `reported` comes with the browser's events, `silent` after it and without any. `later` comes by a
   timer of the page, which a fake clock holds too, with `events` alone. `documentTop` is where the
   browser scrolls the document to, which it does whatever the style sheet says. */
type Change = {
  reported?: Area;
  silent?: Area;
  later?: { area: Partial<Area>; events: BrowserEvent[]; ms: number };
  documentTop?: number;
};

/**
 * What the browser counts getBoundingClientRect() from: the window as laid out, as Chromium does,
 * or the visible area, as WebKit does, where a fixed element at the window's top is then at
 * minus `offsetTop`.
 */
export type RectsFrom = "window" | "visible area";

/**
 * Stands in for a phone's on-screen keyboard, which no headless browser has: it covers the bottom
 * of the page without resizing the window, and the browser may move the visible area down.
 */
export class PhoneKeyboard {
  readonly #page: Page;
  readonly #rectsFrom: RectsFrom;

  private constructor(page: Page, rectsFrom: RectsFrom) {
    this.#page = page;
    this.#rectsFrom = rectsFrom;
  }

  /** To be called before the page is opened. */
  static async of(
    page: Page,
    { rectsFrom = "window" }: { rectsFrom?: RectsFrom } = {},
  ): Promise<PhoneKeyboard> {
    await page.addInitScript((rectsFrom) => {
      const area: { height: number | null; top: number } = {
        height: null,
        top: 0,
      };
      const viewport = window.visualViewport!;
      Object.defineProperties(viewport, {
        height: { get: () => area.height ?? window.innerHeight },
        offsetTop: { get: () => area.top },
        pageTop: { get: () => window.scrollY + area.top },
      });
      if (rectsFrom === "visible area") {
        const measure = Element.prototype.getBoundingClientRect;
        Element.prototype.getBoundingClientRect = function () {
          const { x, y, width, height } = measure.call(this);
          return new DOMRect(x, y - area.top, width, height);
        };
      }
      const report = (events: BrowserEvent[]) => {
        for (const name of events) viewport.dispatchEvent(new Event(name));
      };
      const scrollDocument = (top: number) => {
        /* The page is no higher than its window, and nothing can be scrolled in such a document. */
        document.body.style.minHeight = `${window.innerHeight + top}px`;
        window.scrollTo({ top, behavior: "instant" });
      };
      window.addEventListener("test:visible-area", (event) => {
        const { reported, silent, later, documentTop } = (
          event as CustomEvent<Change>
        ).detail;
        if (documentTop !== undefined) scrollDocument(documentTop);
        if (reported) {
          Object.assign(area, reported);
          report(["resize", "scroll"]);
        }
        if (silent) Object.assign(area, silent);
        if (later)
          setTimeout(() => {
            Object.assign(area, later.area);
            report(later.events);
          }, later.ms);
      });
    }, rectsFrom);
    return new PhoneKeyboard(page, rectsFrom);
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

  /** Moves the visible area down some time after the height was reported, and says nothing of it:
   * iOS reports the new height with the old offset. */
  async movesSilentlyAfter(ms: number, top: number): Promise<void> {
    await this.#change({ later: { area: { top }, events: [], ms } });
  }

  /** Moves the visible area with a `scroll` alone, as iOS does when only its offset changes. */
  async scrollsTo(top: number): Promise<void> {
    await this.#change({ later: { area: { top }, events: ["scroll"], ms: 0 } });
  }

  /** Scrolls the document, which iOS does to show a focused field even where `overflow` is
   * hidden. */
  async scrollsDocumentTo(top: number): Promise<void> {
    await this.#change({ documentTop: top });
  }

  async closes(): Promise<void> {
    await this.#change({ reported: WHOLE });
  }

  /** Closes without any event. */
  async closesSilently(): Promise<void> {
    await this.#change({ silent: WHOLE });
  }

  /** Where the upper and the lower edge of an element are in the visible area, from its top. */
  async inVisibleArea(
    part: Locator,
  ): Promise<{ top: number; bottom: number; areaHeight: number }> {
    return part.evaluate((element, rectsFrom) => {
      const { height, offsetTop } = window.visualViewport!;
      const { top, bottom } = element.getBoundingClientRect();
      const above = rectsFrom === "window" ? offsetTop : 0;
      return { top: top - above, bottom: bottom - above, areaHeight: height };
    }, this.#rectsFrom);
  }

  async #change(change: Change): Promise<void> {
    await this.#page.evaluate((detail) => {
      window.dispatchEvent(new CustomEvent("test:visible-area", { detail }));
    }, change);
  }
}
