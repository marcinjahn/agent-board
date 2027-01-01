import type { BrowserContext, Page } from "@playwright/test";

import { openPlace } from "./navigation";
import { openedSheet, rowOf, shelves } from "./overview";
import { settingsButton, settingsSheet } from "./settings";
import { rectangleOf } from "./support/geometry";
import { expect, test, type TestSessions } from "./support/test";
import { setHidden } from "./support/visibility";

/** What moves stands at its start until a test finishes it. */
async function freezeMotions(
  page: Page,
  context: BrowserContext,
  reducedMotion: "no-preference" | "reduce" = "no-preference",
) {
  await page.emulateMedia({ reducedMotion });
  const devtools = await context.newCDPSession(page);
  await devtools.send("Animation.enable");
  await devtools.send("Animation.setPlaybackRate", { playbackRate: 0 });
}

/** The motions of what is inside `within` that come to an end. */
function motions(page: Page, within = "html") {
  return page.evaluate(
    (selector) =>
      document.getAnimations().flatMap((motion) => {
        const effect = motion.effect as KeyframeEffect;
        const target = effect.target;
        if (
          effect.getComputedTiming().endTime === Infinity ||
          !target?.closest(selector)
        )
          return [];
        const properties = effect
          .getKeyframes()
          .flatMap((frame) => Object.keys(frame))
          .filter(
            (name) =>
              !["offset", "computedOffset", "easing", "composite"].includes(
                name,
              ),
          );
        const terminal = document.querySelector("#terminal-frame");
        return [
          {
            properties,
            duration: Math.round(Number(effect.getTiming().duration)),
            overTerminal:
              terminal !== null &&
              !target.matches(".sheet") &&
              (terminal.contains(target) || target.contains(terminal)),
          },
        ];
      }),
    within,
  );
}

/** The durations of the page's motions, in ms, whichever unit the built stylesheet writes. */
function tokenDurations(page: Page) {
  return page.evaluate(() => {
    const style = getComputedStyle(document.documentElement);
    return [
      "control",
      "reveal-in",
      "reveal-out",
      "fade",
      "move",
      "bar",
      "mark",
      "glide",
      "enter",
      "leave",
      "tint-time",
    ].map((name) => {
      const [, amount, unit] = /^([\d.]+)(ms|s)\b/.exec(
        style.getPropertyValue(`--motion-${name}`).trim(),
      )!;
      return Math.round(Number(amount) * (unit === "s" ? 1000 : 1));
    });
  });
}

/** Something within `within` moves, and only as the page's motions may. */
async function expectMotion(page: Page, within: string) {
  await expect
    .poll(async () => (await motions(page, within)).length)
    .toBeGreaterThan(0);
  const durations = await tokenDurations(page);
  for (const { properties, duration, overTerminal } of await motions(page)) {
    for (const property of properties)
      expect(property).toMatch(
        /^(transform|opacity|color|\w+Color|boxShadow|overlay|display)$/,
      );
    expect(durations).toContain(duration);
    expect(overTerminal).toBe(false);
  }
}

function finishMotions(page: Page) {
  return page.evaluate(() => {
    for (const motion of document.getAnimations())
      if (motion.effect?.getComputedTiming().endTime !== Infinity)
        motion.finish();
  });
}

async function addShelves(sessions: TestSessions) {
  return sessions.add({
    items: shelves(12),
    initiative: {
      name: "catalogue-migration",
      phases: [
        { title: "New ledger", status: "pending" },
        { title: "Old ledger", status: "completed" },
      ],
    },
  });
}

const arrangement = (page: Page) =>
  page.locator(".wrap").getAttribute("data-arrangement");

const closing = (page: Page) =>
  openedSheet(page).locator(".sheet-close:visible, .sheet-back:visible");

const background = (page: Page) =>
  page.evaluate(() => getComputedStyle(document.body).backgroundColor);

function cases() {
  test("the content of a switched place fades in", async ({
    page,
    context,
    sessions,
  }) => {
    const { sid } = await addShelves(sessions);
    await freezeMotions(page, context);
    await page.goto(`/#${sid}`);
    await expect(rowOf(page, "shelf-02")).toBeVisible();
    await finishMotions(page);
    const bar = page.locator("#places-bar");
    const phone = (await arrangement(page)) === "phone";
    const before = phone ? await rectangleOf(bar) : null;

    await openPlace(page, "initiative");
    await expect(page.getByText("New ledger")).toBeVisible();
    await expectMotion(page, "#main-initiative");

    if (phone) {
      await expectMotion(page, ".place-highlight");
      expect(await rectangleOf(bar)).toEqual(before);
    }
    await finishMotions(page);
    await expect(page.locator("[data-arriving]")).toHaveCount(0);
  });

  test("a sheet rises, and a closed one cannot be pressed", async ({
    page,
    context,
    sessions,
  }) => {
    const { sid } = await addShelves(sessions);
    await freezeMotions(page, context);
    await page.goto(`/#${sid}`);
    const sheet = openedSheet(page);

    await rowOf(page, "shelf-02").click();
    await expect(sheet).toContainText("Label shelf 02");
    await expectMotion(page, "#opened-row");
    await finishMotions(page);

    await closing(page).click();
    await expect(sheet).not.toHaveAttribute("open");
    await expect(sheet).toContainText("Label shelf 02");
    await expect(sheet).toHaveCSS("pointer-events", "none");
    await expectMotion(page, "#opened-row");

    await rowOf(page, "shelf-03").click();
    await expect(sheet).toHaveAttribute("open");
    await expect(sheet).toContainText("Label shelf 03");
    await finishMotions(page);

    await closing(page).click();
    await expectMotion(page, "#opened-row");
    await finishMotions(page);
    await expect(sheet).not.toContainText("Label shelf 03");
  });

  test("a fold's rows come and go", async ({ page, context, sessions }) => {
    const { sid } = await addShelves(sessions);
    await freezeMotions(page, context);
    await page.goto(`/#${sid}`);
    await openPlace(page, "initiative");
    const toggle = page.locator("#initiative-completed-toggle");
    await expect(toggle).toBeVisible();
    await finishMotions(page);

    await toggle.click();
    await expect(page.getByText("Old ledger")).toBeVisible();
    await expectMotion(page, "#main-initiative");
    await finishMotions(page);

    await toggle.click();
    await expect(page.locator(".leaving")).toBeAttached();
    await expectMotion(page, ".leaving");
    await finishMotions(page);
    await expect(page.locator(".leaving")).toHaveCount(0);
  });

  test("a long fold copies only the rows in the window as it closes", async ({
    page,
    context,
    sessions,
  }) => {
    const { sid } = await sessions.add({
      initiative: {
        name: "catalogue-migration",
        phases: [
          { title: "New ledger", status: "pending" },
          ...Array.from({ length: 80 }, (_, index) => ({
            title: `Old ledger ${index + 1}`,
            status: "completed" as const,
          })),
        ],
      },
    });
    await freezeMotions(page, context);
    await page.goto(`/#${sid}`);
    await openPlace(page, "initiative");
    const toggle = page.locator("#initiative-completed-toggle");
    await toggle.click();
    await expect(page.getByText("Old ledger 80")).toBeAttached();
    await finishMotions(page);

    /* Pressed and counted in one go: a copy does not stay for long. */
    const { rows, inWindow, copies } = await toggle.evaluate((button) => {
      const boxes = [
        ...document.querySelectorAll("#initiative-completed li"),
      ].map((row) => row.getBoundingClientRect());
      (button as HTMLElement).click();
      return {
        rows: boxes.length,
        inWindow: boxes.filter(
          ({ top, bottom }) => top < innerHeight && bottom > 0,
        ).length,
        copies: document.querySelectorAll(".leaving").length,
      };
    });

    expect(rows).toBeGreaterThan(inWindow);
    expect(copies).toBeGreaterThan(0);
    expect(copies).toBeLessThanOrEqual(inWindow);
  });

  test("what a closed or opened pane shows fades in", async ({
    page,
    context,
    sessions,
  }) => {
    const { sid } = await addShelves(sessions);
    await freezeMotions(page, context);
    await page.goto(`/#${sid}`);
    await expect(rowOf(page, "shelf-02")).toBeVisible();
    test.skip((await arrangement(page)) !== "desk", "Only the desk has panes.");
    await finishMotions(page);

    for (const [button, shown] of [
      ["#sessions-close", "#sessions"],
      ["#sessions-open", "#sessions"],
      ["#terminal-close", "#terminal-rail"],
      ["#terminal-open", ".control-bar"],
    ] as const) {
      await page.locator(button).click();
      await expectMotion(page, shown);
      await finishMotions(page);
    }
  });

  test("a change of arrangement animates nothing", async ({
    page,
    context,
    sessions,
  }) => {
    const { sid } = await addShelves(sessions);
    await freezeMotions(page, context);
    await page.goto(`/#${sid}`);
    await expect(rowOf(page, "shelf-02")).toBeVisible();
    test.skip(
      (await arrangement(page)) !== "desk",
      "Starts from the desk's arrangement.",
    );
    await finishMotions(page);

    await page.setViewportSize({ width: 600, height: 800 });
    await expect(page.locator(".wrap")).toHaveAttribute(
      "data-arrangement",
      "phone",
    );
    expect(await motions(page)).toEqual([]);
  });

  test("a change of the colour scheme starts no motion", async ({
    page,
    context,
  }) => {
    await page.emulateMedia({ colorScheme: "light" });
    await freezeMotions(page, context);
    await page.goto("/");
    await expect(settingsButton(page)).toBeVisible();
    await finishMotions(page);
    const light = await background(page);

    await page.emulateMedia({ colorScheme: "dark" });
    await expect.poll(() => background(page)).not.toBe(light);
    await expect.poll(() => motions(page)).toEqual([]);

    await settingsButton(page).click();
    await finishMotions(page);
    const dark = await background(page);
    await settingsSheet(page)
      .getByRole("group", { name: "Theme", exact: true })
      .getByRole("radio", { name: "Light", exact: true })
      .check();
    await expect.poll(() => background(page)).not.toBe(dark);
    await expect.poll(() => motions(page)).toEqual([]);
  });

  test("a held colour scheme is taken without a motion", async ({
    page,
    context,
  }) => {
    await page.addInitScript(() => {
      Object.defineProperty(navigator, "standalone", { value: true });
    });
    await page.emulateMedia({ colorScheme: "light" });
    await freezeMotions(page, context);
    await page.goto("/");
    await expect(settingsButton(page)).toBeVisible();
    await finishMotions(page);
    const light = await background(page);

    await setHidden(page, true);
    await page.emulateMedia({ colorScheme: "dark" });
    await setHidden(page, false);

    await expect.poll(() => background(page)).not.toBe(light);
    await expect.poll(() => motions(page)).toEqual([]);
  });

  test("nothing moves with reduced motion", async ({
    page,
    context,
    sessions,
  }) => {
    const { sid } = await addShelves(sessions);
    await freezeMotions(page, context, "reduce");
    await page.goto(`/#${sid}`);

    await rowOf(page, "shelf-02").click();
    await expect(openedSheet(page)).toContainText("Label shelf 02");
    expect(await motions(page)).toEqual([]);
    await closing(page).click();
    await expect(openedSheet(page)).not.toContainText("Label shelf 02");
    expect(await motions(page)).toEqual([]);

    await openPlace(page, "initiative");
    expect(await motions(page)).toEqual([]);
    await page.locator("#initiative-completed-toggle").click();
    await expect(page.getByText("Old ledger")).toBeVisible();
    expect(await motions(page)).toEqual([]);
  });
}

cases();

test.describe("in a narrow upright window", { tag: "@any-size" }, () => {
  test.use({ viewport: { width: 820, height: 1180 }, hasTouch: true });
  cases();
});
