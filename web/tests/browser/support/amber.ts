import type { Locator } from "@playwright/test";

/** Whether any part of the element is drawn in the colour of what waits for the user. */
export function isAmber(locator: Locator): Promise<boolean> {
  return locator.evaluate((element) => {
    const probe = document.body.appendChild(document.createElement("i"));
    const amber = ["--needs", "--needs-edge"].map((name) => {
      probe.style.color = `var(${name})`;
      return getComputedStyle(probe).color;
    });
    probe.remove();
    return [element, ...element.querySelectorAll("*")].some((part) => {
      const style = getComputedStyle(part);
      return [
        style.color,
        style.backgroundColor,
        style.borderTopWidth === "0px" ? "" : style.borderTopColor,
        style.fill,
        style.stroke,
      ].some((color) => amber.includes(color));
    });
  });
}
