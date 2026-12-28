import { expect, type Locator } from "@playwright/test";

/** Where an element is on screen, in CSS px from the window's top left corner. */
export function rectangleOf(locator: Locator) {
  return locator.evaluate((element) => {
    const { left, top, right, bottom, width, height } =
      element.getBoundingClientRect();
    return { left, top, right, bottom, width, height };
  });
}

/** Whether `part` of a line that is one line high is on it, or dropped to below it. A part that is
 * neither, cut at an edge of the line, fails. */
export async function placeInLine(
  part: Locator,
  line: Locator,
): Promise<"on the line" | "dropped"> {
  const [inner, outer] = [await rectangleOf(part), await rectangleOf(line)];
  const tolerance = 0.5;
  if (inner.top >= outer.bottom - tolerance) return "dropped";
  const message = `a part at ${JSON.stringify(inner)} of a line at ${JSON.stringify(outer)}`;
  expect(inner.left, message).toBeGreaterThanOrEqual(outer.left - tolerance);
  expect(inner.top, message).toBeGreaterThanOrEqual(outer.top - tolerance);
  expect(inner.right, message).toBeLessThanOrEqual(outer.right + tolerance);
  expect(inner.bottom, message).toBeLessThanOrEqual(outer.bottom + tolerance);
  return "on the line";
}

/** The places of the parts of a line that is one line high, given in their order. After a dropped
 * part every later one is dropped too, and a part on the line begins where the one before it
 * ends. */
export async function placesInLine(line: Locator, parts: Locator[]) {
  const places: Awaited<ReturnType<typeof placeInLine>>[] = [];
  for (const [index, part] of parts.entries()) {
    const place = await placeInLine(part, line);
    if (places.at(-1) === "dropped")
      expect(place, `part ${index}, after a dropped one`).toBe("dropped");
    else if (place === "on the line" && index > 0) {
      const before = await rectangleOf(parts[index - 1]);
      const gap = (await rectangleOf(part)).left - before.right;
      expect(Math.abs(gap), `the gap before part ${index}`).toBeLessThanOrEqual(
        0.5,
      );
    }
    places.push(place);
  }
  return places;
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
