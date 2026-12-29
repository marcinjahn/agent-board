import type { Locator } from "@playwright/test";

/** Whether any part of the element is drawn in the colour of what waits for the user. */
export async function isAmber(locator: Locator): Promise<boolean> {
  return (await amberParts(locator)).length > 0;
}

/** The texts of the parts of the element, itself among them, that are drawn in that colour. */
export function amberParts(locator: Locator): Promise<string[]> {
  return locator.evaluate((element) => {
    const probe = document.body.appendChild(document.createElement("i"));
    const amber = ["--needs", "--needs-edge"].map((name) => {
      probe.style.color = `var(${name})`;
      return getComputedStyle(probe).color;
    });
    probe.remove();
    return [element, ...element.querySelectorAll("*")]
      .filter((part) => {
        const style = getComputedStyle(part);
        return [
          style.color,
          style.backgroundColor,
          style.borderTopWidth === "0px" ? "" : style.borderTopColor,
          style.fill,
          style.stroke,
        ].some((color) => amber.includes(color));
      })
      .map((part) => part.textContent?.trim() || part.tagName);
  });
}
