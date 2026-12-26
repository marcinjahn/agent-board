import type { Locator } from "@playwright/test";

/** Where an element is on screen, in CSS px from the window's top left corner. */
export function rectangleOf(locator: Locator) {
  return locator.evaluate((element) => {
    const { left, top, right, bottom, width, height } =
      element.getBoundingClientRect();
    return { left, top, right, bottom, width, height };
  });
}

/** How far an element is scrolled and how much of it there is; `html` stands for the document. */
export function scrollOf(locator: Locator) {
  return locator.evaluate((element) => ({
    left: element.scrollLeft,
    top: element.scrollTop,
    width: element.scrollWidth,
    height: element.scrollHeight,
    visibleWidth: element.clientWidth,
    visibleHeight: element.clientHeight,
  }));
}
