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

/** How large the words and drawings of `part` are together, a drawing with its stroke, and by how
 * many CSS px they reach out of `outer`, or out of a parent of theirs within it that cuts what
 * leaves it. Words and drawings that are cut off count with their whole size. */
export async function inkOf(part: Locator, outer: Locator) {
  return part.evaluate(
    (element, outer) => {
      const inks: { box: DOMRect; parent: Element }[] = [];
      const drawingOf = (svg: SVGSVGElement) => {
        const scale = svg.getBoundingClientRect();
        const { x, y, width } = svg.viewBox.baseVal;
        const unit = scale.width / width;
        for (const path of svg.querySelectorAll("path")) {
          const style = getComputedStyle(path);
          const half =
            style.stroke === "none" ? 0 : parseFloat(style.strokeWidth) / 2;
          const box = path.getBBox();
          inks.push({
            box: new DOMRect(
              scale.left + (box.x - x - half) * unit,
              scale.top + (box.y - y - half) * unit,
              (box.width + 2 * half) * unit,
              (box.height + 2 * half) * unit,
            ),
            parent: svg.parentElement!,
          });
        }
      };
      const collect = (node: Node) => {
        if (node instanceof SVGSVGElement) return drawingOf(node);
        if (node instanceof Text) {
          const range = document.createRange();
          range.selectNodeContents(node);
          for (const box of range.getClientRects())
            inks.push({ box, parent: node.parentElement! });
        }
        node.childNodes.forEach(collect);
      };
      collect(element);
      if (!inks.length) throw new Error("the part has nothing drawn");

      let cutOff = 0;
      for (const { box, parent } of inks)
        for (
          let holder: Element | null = parent;
          holder;
          holder = holder === outer ? null : holder.parentElement
        ) {
          const { overflowX, overflowY } = getComputedStyle(holder);
          if (holder !== outer && overflowX + overflowY === "visiblevisible")
            continue;
          const edges = holder.getBoundingClientRect();
          cutOff = Math.max(
            cutOff,
            edges.left - box.left,
            box.right - edges.right,
            edges.top - box.top,
            box.bottom - edges.bottom,
          );
        }
      const left = Math.min(...inks.map(({ box }) => box.left));
      const right = Math.max(...inks.map(({ box }) => box.right));
      const top = Math.min(...inks.map(({ box }) => box.top));
      const bottom = Math.max(...inks.map(({ box }) => box.bottom));
      return { width: right - left, height: bottom - top, cutOff };
    },
    await outer.elementHandle(),
  );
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
