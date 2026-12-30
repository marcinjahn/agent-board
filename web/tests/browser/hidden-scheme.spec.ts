import type { Page } from "@playwright/test";

import { expect, test } from "./support/test";
import { setHidden } from "./support/visibility";

const background = (page: Page) =>
  page.evaluate(() => getComputedStyle(document.body).backgroundColor);

for (const [held, other] of [
  ["dark", "light"],
  ["light", "dark"],
] as const) {
  test(
    `a hidden app keeps the ${held} colours until it is shown`,
    { tag: "@any-size" },
    async ({ page }) => {
      await page.addInitScript(() => {
        Object.defineProperty(navigator, "standalone", { value: true });
      });
      await page.emulateMedia({ colorScheme: other });
      await page.goto("/");
      const otherBackground = await background(page);
      await page.emulateMedia({ colorScheme: held });
      const heldBackground = await background(page);
      expect(heldBackground).not.toBe(otherBackground);

      await setHidden(page, true);
      await page.emulateMedia({ colorScheme: other });

      await expect(page.locator("body")).toHaveCSS(
        "background-color",
        heldBackground,
      );

      await setHidden(page, false);

      await expect(page.locator("body")).toHaveCSS(
        "background-color",
        otherBackground,
      );
      await expect(page.locator("html")).not.toHaveAttribute("data-theme");
    },
  );
}

test(
  "a page without its styles is dark on a dark system",
  { tag: "@any-size" },
  async ({ page }) => {
    /* The script goes with the stylesheet: only the document itself is left to say the colours. */
    await page.route(/\/assets\//, (route) => route.abort());
    await page.emulateMedia({ colorScheme: "dark" });
    await page.goto("/");

    const canvas = await page.evaluate(() => {
      const probe = document.body.appendChild(document.createElement("div"));
      probe.style.backgroundColor = "Canvas";
      return getComputedStyle(probe).backgroundColor;
    });

    const channels = canvas.match(/\d+/g)!.slice(0, 3).map(Number);
    expect(Math.max(...channels), canvas).toBeLessThan(64);
  },
);

for (const { system, theme, shown } of [
  { system: "light", theme: null, shown: "light" },
  { system: "dark", theme: null, shown: "dark" },
  { system: "light", theme: "dark", shown: "dark" },
  { system: "dark", theme: "light", shown: "light" },
] as const)
  test(
    `the ground is there before the stylesheet: ${theme ?? "no"} theme on a ${system} system`,
    { tag: "@any-size" },
    async ({ page }) => {
      await page.addInitScript((chosen) => {
        if (chosen) localStorage.setItem("agent-board.theme", chosen);
      }, theme);
      await page.emulateMedia({ colorScheme: system });
      await page.route(/\/assets\//, (route) => route.abort());

      await page.goto("/");

      await expect(page.locator("html")).toHaveCSS(
        "background-color",
        shown === "dark" ? "rgb(17, 19, 24)" : "rgb(238, 240, 244)",
      );
    },
  );
