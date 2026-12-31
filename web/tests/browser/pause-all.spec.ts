import type { Locator, Page } from "@playwright/test";

import { backToList } from "./navigation";
import { expectFittingStep } from "./support/fitting-step";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";
import { useWideFont } from "./support/wide-font";
import { giveTag } from "./tagged-sessions";

const working = { state: "working", minutes: 1 } as const;

const RAIL_VIEWPORT = { width: 932, height: 430 };

const NOBODY = {
  asked: [],
  held: [],
  notReached: [],
  leftAlone: { idle: 0, alreadyPaused: 0, cannotBePaused: 0, starting: 0 },
};

const EVERY_SENTENCE = {
  asked: [
    { sid: "shop", title: "Shop" },
    { sid: "mill", title: "Mill" },
  ],
  held: [{ sid: "harbor", title: "Harbor" }],
  notReached: [
    { sid: "bakery", title: "Bakery", reason: "", kind: "not_answering" },
    { sid: "orchard", title: "Orchard", reason: "", kind: "not_saved" },
    { sid: "library", title: "Library", reason: "", kind: "something_newer" },
  ],
  leftAlone: { idle: 3, alreadyPaused: 1, cannotBePaused: 1, starting: 1 },
};

const SENTENCES = [
  "2 asked to pause.",
  "1 waits for a question: Harbor.",
  "1 did not answer: Bakery.",
  "1 could not be saved, so it was not asked: Orchard.",
  "1 could not be reached: Library.",
  "1 cannot be paused from the board.",
  "3 idle sessions were left alone.",
];

const button = (page: Page) => page.locator("#pause-all-open");
const question = (page: Page) => page.locator("#pause-all-question");
const report = (page: Page) => page.locator("#pause-all-report");
const arrow = (page: Page) => page.locator("#pause-target-open");
const targets = (page: Page) =>
  page.getByRole("radiogroup", { name: "Choose what to pause" });
/** The entry of the open list whose name begins with `name`. */
const target = (page: Page, name: string) =>
  targets(page).getByRole("radio", { name: new RegExp(`^${name}`) });

async function chooseTarget(page: Page, name: string): Promise<void> {
  await arrow(page).click();
  await target(page, name).click();
  await expect(targets(page)).toHaveCount(0);
}

/** Answers that each session in `sids` can be paused. */
async function allowPausing(page: Page, sids: string[]): Promise<void> {
  const sessions = Object.fromEntries(
    sids.map((sid) => [sid, { pausable: true }]),
  );
  await page.route("**/api/session-controls", (route) =>
    route.fulfill({ json: { sessions } }),
  );
}

/** Answers each Pause all with `answer`, and gives back the bodies that were sent. */
async function takePauses(
  page: Page,
  answer: () => { status?: number; json: object },
  until: Promise<void> = Promise.resolve(),
): Promise<unknown[]> {
  const sent: unknown[] = [];
  await page.route("**/api/pauses", async (route) => {
    sent.push(route.request().postDataJSON());
    await until;
    await route.fulfill(answer());
  });
  return sent;
}

async function openList(
  page: Page,
  sid: string,
  isMobile: boolean,
): Promise<void> {
  await page.goto(`/#${sid}`);
  if (isMobile) await backToList(page);
  await expect(page.locator("#tabs")).toBeVisible();
}

/** Expects `part` whole inside `outer`, with nothing of it wider than its own box. */
async function expectFits(
  part: Locator,
  outer: Locator,
  about: string,
): Promise<void> {
  const box = await rectangleOf(part);
  const around = await rectangleOf(outer);
  const where = `${about}: ${JSON.stringify({ box, around })}`;
  expect(box.left, where).toBeGreaterThanOrEqual(around.left - 0.5);
  expect(box.right, where).toBeLessThanOrEqual(around.right + 0.5);
  const tooWide = await part.evaluate((element) =>
    [element, ...element.querySelectorAll("p, button, div")]
      .filter((one) => one.scrollWidth > one.clientWidth + 1)
      .map((one) => one.textContent),
  );
  expect(tooWide, about).toEqual([]);
}

test("Pause all asks first, and is taken back by Escape, by Cancel and by time", async ({
  page,
  sessions,
  isMobile,
}) => {
  const added = await sessions.addAll([
    { turn: working },
    { turn: working },
    {},
  ]);
  await allowPausing(
    page,
    added.map(({ sid }) => sid),
  );
  const sent = await takePauses(page, () => ({ json: NOBODY }));
  await page.clock.install();
  await openList(page, added[0].sid, isMobile);

  await expect(button(page)).toHaveAccessibleName("Pause all (2)");
  await expect(button(page)).toHaveText("Pause all (2)");
  const place = isMobile ? ".list-foot" : ".sessions-foot";
  await expect(page.locator(place).locator("#pause-all-open")).toBeVisible();

  const ask = async () => {
    await button(page).click();
    await expect(question(page)).toBeFocused();
    await expect(question(page)).toHaveAccessibleName(
      "Pause 2 working sessions?",
    );
  };
  await ask();
  await expect(question(page)).toContainText(
    "Force pause tells them to wrap up now instead of finishing what they have in hand.",
  );
  await page.keyboard.press("Escape");
  await expect(question(page)).toHaveCount(0);
  await expect(button(page)).toBeFocused();

  await ask();
  await question(page).getByRole("button", { name: "Cancel" }).click();
  await expect(question(page)).toHaveCount(0);
  await expect(button(page)).toBeFocused();

  await ask();
  await page.clock.runFor(5000);
  await expect(question(page)).toHaveCount(0);
  await expect(button(page)).toBeFocused();
  expect(sent).toEqual([]);
});

for (const { answer, force } of [
  { answer: "Pause", force: false },
  { answer: "Force pause", force: true },
])
  test(`${answer} is sent once, and its report stays until it is dismissed`, async ({
    page,
    sessions,
    isMobile,
  }) => {
    const { sid } = await sessions.add({ turn: working });
    await allowPausing(page, [sid]);
    let release = () => {};
    const released = new Promise<void>((resolve) => (release = resolve));
    const sent = await takePauses(
      page,
      () => ({ json: EVERY_SENTENCE }),
      released,
    );
    await openList(page, sid, isMobile);
    const line = await rectangleOf(button(page));
    /** Expects `part` between the list and the line of the button, which stays where it was. */
    const expectAboveLine = async (part: Locator) => {
      const box = await rectangleOf(part);
      const opener = await rectangleOf(button(page));
      expect(box.bottom).toBeLessThanOrEqual(opener.top);
      if (isMobile) return;
      const list = await rectangleOf(page.locator("#tabs"));
      const settings = await rectangleOf(page.locator("#settings-open"));
      expect(opener).toEqual(line);
      expect(box.top).toBeGreaterThanOrEqual(list.bottom);
      expect(box.left).toBeCloseTo(opener.left, 0);
      expect(box.right).toBeCloseTo(settings.right, 0);
    };

    await button(page).click();
    await expect(question(page)).toHaveAccessibleName(
      "Pause 1 working session?",
    );
    await expectAboveLine(question(page));
    await question(page)
      .getByRole("button", { name: answer, exact: true })
      .click();
    await expect.poll(() => sent.length).toBe(1);
    await expect(button(page)).toHaveAttribute("aria-disabled", "true");
    await button(page).click({ force: true });
    await expect(question(page)).toHaveCount(0);
    release();

    const said = report(page).getByRole("status");
    await expect(said.locator("p")).toHaveText(SENTENCES);
    expect(sent).toEqual([{ force }]);

    await expectAboveLine(report(page));

    await report(page).getByRole("button", { name: "Dismiss" }).click();
    await expect(report(page)).toHaveCount(0);
    await expect(button(page)).toBeFocused();
  });

test("a Pause all that failed says so", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ turn: working });
  await allowPausing(page, [sid]);
  await takePauses(page, () => ({
    status: 500,
    json: { error: "out of order" },
  }));
  await openList(page, sid, isMobile);
  await button(page).click();
  await question(page)
    .getByRole("button", { name: "Pause", exact: true })
    .click();
  await expect(report(page).getByRole("status")).toHaveText(
    "That did not work. Try again.",
  );
});

test("with no session at work Pause all is disabled and says why", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add();
  await allowPausing(page, [sid]);
  await openList(page, sid, isMobile);
  await expect(button(page)).toHaveAccessibleName("Pause all (0)");
  await expect(button(page)).toBeDisabled();
  await expect(button(page)).toHaveAttribute("title", "No session is working");
  await button(page).click({ force: true });
  await expect(question(page)).toHaveCount(0);
});

test("a chosen session tag is what the press pauses, and is kept over a reload", async ({
  page,
  board,
  sessions,
  isMobile,
}) => {
  const added = await sessions.addAll([
    { turn: working },
    { turn: working },
    { turn: working },
    {},
  ]);
  const [{ sid }, second] = added;
  await giveTag(board, sid, "teal");
  await giveTag(board, second.sid, "teal");
  await allowPausing(
    page,
    added.map((one) => one.sid),
  );
  const sent = await takePauses(page, () => ({ json: EVERY_SENTENCE }));
  await openList(page, sid, isMobile);
  await expect(button(page)).toHaveAccessibleName("Pause all (3)");
  await expect(arrow(page)).toHaveAccessibleName("Choose what to pause");
  await expect(arrow(page)).toHaveAttribute("aria-expanded", "false");

  await arrow(page).click();
  await expect(arrow(page)).toHaveAttribute("aria-expanded", "true");
  await expect(targets(page).getByRole("radio")).toContainText([
    "All sessions",
    "Sky",
    "Teal",
    "Lime",
    "Pink",
    "Purple",
  ]);
  await expect(targets(page).locator(".pause-target-number")).toHaveText([
    "3",
    "0",
    "2",
    "0",
    "0",
    "0",
  ]);
  await expect(target(page, "All sessions")).toBeChecked();
  await target(page, "Teal").click();
  await expect(targets(page)).toHaveCount(0);
  await expect(arrow(page)).toBeFocused();
  await expect(button(page)).toHaveAccessibleName("Pause Teal (2)");
  await expect(button(page)).toHaveAttribute("title", "Pause Teal (2)");
  await expect(button(page).locator(".tag-square")).toBeVisible();
  expect(sent).toEqual([]);

  await button(page).click();
  await expect(question(page)).toHaveAccessibleName(
    "Pause 2 working sessions tagged teal?",
  );
  await question(page)
    .getByRole("button", { name: "Pause", exact: true })
    .click();
  const said = report(page).getByRole("status").locator("p");
  await expect(said).toHaveText(["Sessions tagged teal:", ...SENTENCES]);
  expect(sent).toEqual([{ force: false, tag: "teal" }]);

  await page.goto("about:blank");
  await openList(page, sid, isMobile);
  await expect(button(page)).toHaveAccessibleName("Pause Teal (2)");

  await chooseTarget(page, "All sessions");
  await expect(button(page)).toHaveAccessibleName("Pause all (3)");
});

test("a target with no session at work stays, and says which tag has none", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ turn: working });
  await allowPausing(page, [sid]);
  await openList(page, sid, isMobile);
  await chooseTarget(page, "Lime");

  await expect(button(page)).toHaveAccessibleName("Pause Lime (0)");
  await expect(button(page)).toBeDisabled();
  await expect(button(page)).toHaveAttribute(
    "title",
    "No session tagged lime is working",
  );
  await button(page).click({ force: true });
  await expect(question(page)).toHaveCount(0);
  await expect(arrow(page)).toBeEnabled();
});

test("the list of targets is worked by keyboard, and left by Escape, its arrow and a press outside", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ turn: working });
  await allowPausing(page, [sid]);
  const sent = await takePauses(page, () => ({ json: NOBODY }));
  await openList(page, sid, isMobile);
  await expect(button(page)).toHaveAccessibleName("Pause all (1)");

  await button(page).focus();
  await page.keyboard.press("Tab");
  await expect(arrow(page)).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(target(page, "All sessions")).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(target(page, "Sky")).toBeFocused();
  await expect(target(page, "All sessions")).toBeChecked();
  await page.keyboard.press("Escape");
  await expect(targets(page)).toHaveCount(0);
  await expect(arrow(page)).toBeFocused();

  await arrow(page).click();
  await arrow(page).click();
  await expect(targets(page)).toHaveCount(0);
  await expect(arrow(page)).toBeFocused();

  await button(page).click();
  await expect(question(page)).toBeVisible();
  await arrow(page).click();
  await expect(targets(page)).toBeVisible();
  await expect(question(page)).toHaveCount(0);

  /* Below the only row, where nothing is pressed. */
  const list = await rectangleOf(page.locator("#tabs"));
  await page.mouse.click((list.left + list.right) / 2, list.bottom - 4);
  await expect(targets(page)).toHaveCount(0);

  await arrow(page).click();
  await button(page).click();
  await expect(targets(page)).toHaveCount(0);
  await expect(question(page)).toBeVisible();
  expect(sent).toEqual([]);
});

test("a board without session controls has no Pause all, and the groups it had", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ turn: working });
  await page.route("**/api/session-controls", (route) =>
    route.fulfill({ status: 404, json: { error: "not found" } }),
  );
  const answered = page.waitForResponse("**/api/session-controls");
  await openList(page, sid, isMobile);
  await (await answered).finished();
  await expect(page.locator("#sessions-running")).toBeVisible();
  await expect(page.locator("#sessions-paused")).toHaveCount(0);
  await expect(button(page)).toHaveCount(0);
});

/* `words` is what the main part says on the desk, and `onPhone` what it says on a phone. The page's
   own font is the machine's, so `onPhone` is null where its width decides the words. */
for (const { width, font, words, onPhone } of [
  {
    width: 184,
    font: "the page's own font",
    words: "All",
    onPhone: null,
  },
  { width: 184, font: "a wide font", words: "All", onPhone: "All" },
  { width: 236, font: "a wide font", words: "Pause all" },
  { width: 360, font: "a wide font", words: "Pause all" },
])
  test(`Pause all, its question and its report fit a phone or a list of ${width} px in ${font}`, async ({
    page,
    sessions,
    isMobile,
  }) => {
    test.skip(isMobile && width !== 184, "a phone's list has one width");
    const { sid } = await sessions.add({ turn: working });
    const says = isMobile ? (onPhone ?? null) : words;
    await expectAllFits(page, sid, { width, font, isMobile, words: says });
  });

test.describe("by touch on the desk", () => {
  test.skip(({ isMobile }) => isMobile, "a phone is touched in every case");
  test.use({ viewport: { width: 1133, height: 744 }, hasTouch: true });

  for (const { width, words } of [
    { width: 184, words: "" },
    { width: 236, words: "All" },
    { width: 360, words: "Pause all" },
  ])
    test(`Pause all, its question and its report fit a list of ${width} px in a wide font`, async ({
      page,
      sessions,
    }) => {
      const { sid } = await sessions.add({ turn: working });
      const font = "a wide font";
      const by = { width, font, isMobile: false, words };
      await expectAllFits(page, sid, by);
    });
});

/** Expects nothing of Pause all to be cut off or to overflow, before, while and after it asks. */
async function expectAllFits(
  page: Page,
  sid: string,
  {
    width,
    font,
    isMobile,
    words,
  }: {
    width: number;
    font: string;
    isMobile: boolean;
    words: string | null;
  },
): Promise<void> {
  await allowPausing(page, [sid]);
  await takePauses(page, () => ({ json: EVERY_SENTENCE }));
  if (isMobile) await page.setViewportSize({ width: 320, height: 667 });
  else
    await page.addInitScript((stored) => {
      localStorage.setItem("agent-board.sessions", stored);
      localStorage.setItem("agent-board.terminal", "closed");
    }, String(width));
  await openList(page, sid, isMobile);
  if (font === "a wide font") await useWideFont(page);

  const holder = page.locator(isMobile ? ".list-foot" : ".sessions-foot");
  const expectTargets = async (part: Locator) => {
    for (const target of await part.getByRole("button").all()) {
      await expectFits(target, holder, "a button");
      if (isMobile)
        expect((await rectangleOf(target)).height).toBeGreaterThanOrEqual(44);
    }
  };
  await expect(button(page)).toHaveAccessibleName("Pause all (1)");
  await expect(button(page)).toContainText("(1)");
  const said = words ?? (await expectFittingStep(button(page), "all"));
  await expect(button(page).locator(".pause-all-verb")).toBeVisible({
    visible: said.startsWith("Pause"),
  });
  await expect(button(page).locator(".pause-all-words")).toBeVisible({
    visible: said !== "",
  });
  await expectTargets(holder);
  if (isMobile)
    expect((await rectangleOf(arrow(page))).width).toBeGreaterThanOrEqual(44);

  await arrow(page).click();
  await expectFits(targets(page), holder, "the list of targets");
  for (const entry of await targets(page).getByRole("radio").all()) {
    await expectFits(entry, targets(page), "a target");
    if (isMobile)
      expect((await rectangleOf(entry)).height).toBeGreaterThanOrEqual(44);
  }
  await target(page, "Teal").click();
  await expect(button(page)).toHaveAccessibleName("Pause Teal (0)");
  await expect(button(page).locator(".tag-square")).toBeVisible();
  await expect(button(page)).toContainText("(0)");
  await expectTargets(holder);
  await chooseTarget(page, "All sessions");

  await button(page).click();
  await expectFits(question(page), holder, "the question");
  await expectTargets(question(page));
  await question(page)
    .getByRole("button", { name: "Pause", exact: true })
    .click();
  await expect(report(page)).toBeVisible();
  await expectFits(report(page), holder, "the report");
  await expectTargets(report(page));
  expect(
    await page.evaluate(
      () =>
        document.documentElement.scrollWidth -
        document.documentElement.clientWidth,
    ),
  ).toBe(0);
}

test.describe("at the foot of the sessions", () => {
  test.skip(({ isMobile }) => isMobile, "a phone's list has a foot of its own");
  test.use({ viewport: { width: 1133, height: 744 } });

  const column = (page: Page) => page.locator("#sessions");
  const foot = (page: Page) => page.locator("#sessions-foot");

  test("in a low window the sessions scroll as a whole, down to the question or the report that opens", async ({
    page,
    sessions,
  }) => {
    const [{ sid }] = await sessions.addAll([
      { turn: working },
      ...Array.from({ length: 5 }, () => ({})),
    ]);
    await allowPausing(page, [sid]);
    await takePauses(page, () => ({ json: EVERY_SENTENCE }));
    await openList(page, sid, false);
    await expect(button(page)).toBeVisible();
    const heightOf = async (part: string) =>
      (await rectangleOf(page.locator(part))).height;
    const least =
      (await heightOf("#start-bar")) + 120 + (await heightOf("#sessions-foot"));
    await page.setViewportSize({ width: 1133, height: Math.floor(least) - 20 });

    await expect
      .poll(async () => {
        const { height, visibleHeight } = await scrollOf(column(page));
        return height - visibleHeight;
      })
      .toBeGreaterThan(0);
    const last = await rectangleOf(foot(page));
    expect(last.top).toBeGreaterThanOrEqual(
      (await rectangleOf(page.locator("#tabs"))).bottom - 0.5,
    );
    const { top, height } = await scrollOf(column(page));
    const upperEdge = (await rectangleOf(column(page))).top;
    expect(last.bottom - upperEdge + top).toBeCloseTo(height, 0);

    const expectWhole = async (part: Locator) => {
      await expect(part).toBeInViewport({ ratio: 1 });
      const box = await rectangleOf(part);
      const seen = await rectangleOf(column(page));
      expect(box.top).toBeGreaterThanOrEqual(seen.top - 0.5);
      expect(box.bottom).toBeLessThanOrEqual(seen.bottom + 0.5);
      for (const around of [".wrap", "html"])
        expect(
          await scrollOf(page.locator(around)),
          `the scroll of ${around}`,
        ).toMatchObject({ left: 0, top: 0 });
    };
    await button(page).click();
    await expect(question(page)).toBeFocused();
    await expectWhole(question(page));
    await question(page)
      .getByRole("button", { name: "Pause", exact: true })
      .click();
    await expect(report(page)).toBeVisible();
    await expectWhole(report(page));
  });

  test("in a low window the list of targets is in sight and scrolls to its last entry", async ({
    page,
    sessions,
  }) => {
    const [{ sid }] = await sessions.addAll([
      { turn: working },
      ...Array.from({ length: 5 }, () => ({})),
    ]);
    await allowPausing(page, [sid]);
    await openList(page, sid, false);
    await expect(button(page)).toBeVisible();
    await page.setViewportSize({ width: 1133, height: 240 });

    await arrow(page).click();
    await expect(targets(page)).toBeInViewport({ ratio: 1 });
    const { height, visibleHeight } = await scrollOf(targets(page));
    expect(height).toBeGreaterThan(visibleHeight);
    for (let step = 0; step < 5; step++) await page.keyboard.press("ArrowDown");
    await expect(target(page, "Purple")).toBeFocused();
    await expect(target(page, "Purple")).toBeInViewport({ ratio: 1 });
  });

  for (const { input, hasTouch } of [
    { input: "a mouse", hasTouch: false },
    { input: "a finger", hasTouch: true },
  ])
    test.describe(`with ${input}`, () => {
      test.use({ hasTouch });

      test("in a low window the question and the report come into sight with the buttons below them, where both fit", async ({
        page,
        sessions,
      }) => {
        const added = await sessions.addAll([
          { turn: working },
          ...Array.from({ length: 5 }, () => ({})),
        ]);
        await allowPausing(page, [added[0].sid]);
        await takePauses(page, () => ({ json: EVERY_SENTENCE }));
        await openList(page, added[0].sid, false);
        await useWideFont(page);
        await expect(button(page)).toHaveAccessibleName("Pause all (1)");

        const ask = async () => {
          await button(page).click();
          await expect(question(page)).toBeFocused();
        };
        const pause = () =>
          question(page)
            .getByRole("button", { name: "Pause", exact: true })
            .click();
        /* From the upper edge of `part` down to the lower edge of the buttons. */
        const withButtons = async (part: Locator) =>
          (await rectangleOf(button(page))).bottom -
          (await rectangleOf(part)).top;

        await ask();
        const asked = (await rectangleOf(question(page))).height;
        const askedWithButtons = await withButtons(question(page));
        await pause();
        await expect(report(page)).toBeVisible();
        const reportedWithButtons = await withButtons(report(page));
        await report(page).getByRole("button", { name: "Dismiss" }).click();

        const around =
          page.viewportSize()!.height -
          (await rectangleOf(column(page))).height;
        /* The column, not the window, gets `height` px, and starts at its head. */
        const lower = async (height: number) => {
          await page.setViewportSize({
            width: 1133,
            height: Math.ceil(height + around),
          });
          await column(page).evaluate((element) => (element.scrollTop = 0));
        };
        const expectInSight = async (...parts: Locator[]) => {
          const seen = await rectangleOf(column(page));
          for (const part of parts) {
            const box = await rectangleOf(part);
            expect(box.top).toBeGreaterThanOrEqual(seen.top - 0.5);
            expect(box.bottom).toBeLessThanOrEqual(seen.bottom + 0.5);
          }
          await expectFrameStill();
        };
        const expectFrameStill = async () => {
          for (const frame of [".wrap", "html"])
            expect(
              await scrollOf(page.locator(frame)),
              `the scroll of ${frame}`,
            ).toMatchObject({ left: 0, top: 0 });
        };
        const settings = page.locator("#settings-open");

        let release = () => {};
        const released = new Promise<void>((resolve) => (release = resolve));
        await takePauses(page, () => ({ json: EVERY_SENTENCE }), released);

        await lower(askedWithButtons + 12);
        await ask();
        await expectInSight(question(page), button(page), settings);
        await pause();
        await lower(reportedWithButtons + 12);
        release();
        await expect(report(page)).toBeVisible();
        await expectInSight(report(page), button(page), settings);
        await report(page).getByRole("button", { name: "Dismiss" }).click();

        await lower(asked + 12);
        await ask();
        await expectInSight(question(page));
        await page.keyboard.press("Escape");

        await lower(asked - 40);
        await ask();
        expect((await rectangleOf(question(page))).top).toBeCloseTo(
          (await rectangleOf(column(page))).top,
          0,
        );
        await expectFrameStill();
      });
    });

  for (const { length, count } of [
    { length: "short", count: 2 },
    { length: "long", count: 20 },
  ])
    test(`Tab goes from the head over the rows of a ${length} list to the foot`, async ({
      page,
      sessions,
    }) => {
      const added = await sessions.addAll(
        Array.from({ length: count }, () => ({ turn: working })),
      );
      await allowPausing(page, [added[0].sid]);
      await openList(page, added[0].sid, false);
      await expect(button(page)).toHaveAccessibleName("Pause all (1)");
      const rows = page.locator("#tabs .tab");
      await expect(rows).toHaveCount(count);
      const ids = await rows.evaluateAll((all) => all.map(({ id }) => id));
      const focused = () =>
        page.evaluate(
          () =>
            document.activeElement!.id || document.activeElement!.textContent,
        );
      const follow = async (expected: string[], key = "Tab") => {
        for (const next of expected) {
          await page.keyboard.press(key);
          expect(await focused(), `after ${key}`).toBe(next);
        }
      };

      const line = page.locator("#tabs-more");
      await page.locator("#start-open").focus();
      await follow(["sessions-close", ...ids]);
      await expect(line).toBeHidden();
      await follow([
        "pause-all-open",
        "pause-target-open",
        "settings-open",
        "sessions-handle",
      ]);

      await page.locator("#tabs").evaluate((element) => {
        element.scrollTop = 0;
      });
      if (length === "short") await expect(line).toBeHidden();
      else {
        await expect(line).toBeVisible();
        await button(page).focus();
        /* The browser scrolls the list on whenever the line gets the focus, and at the end of the list
           the line goes. So it gets the focus once. */
        await follow(["tabs-more"], "Shift+Tab");
        await follow(["pause-all-open"]);
      }

      await button(page).click();
      await expect(question(page)).toBeFocused();
      await button(page).focus();
      await follow([
        "pause-target-open",
        "Pause",
        "Force pause",
        "Cancel",
        "settings-open",
      ]);
    });

  test("closing and opening the sessions keeps the focus on their buttons, and an open question with Pause all", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ turn: working });
    await allowPausing(page, [sid]);
    await openList(page, sid, false);
    const rail = page.locator("#sessions-rail");

    for (const id of ["#pause-all-open", "#settings-open"]) {
      await foot(page).locator(id).focus();
      await page.keyboard.press("[");
      await expect(rail.locator("button:focus")).toHaveCount(1);
      await page.keyboard.press("[");
      await expect(page.locator("#sessions-close")).toBeFocused();
      await expect(foot(page).locator(id)).toBeVisible();
    }

    await button(page).click();
    await expect(foot(page).locator("#pause-all-question")).toBeVisible();
    await page.locator("#sessions-close").click();
    await expect(
      rail.locator(".pause-all-panel #pause-all-question"),
    ).toBeVisible();
    await expect(
      rail.locator("#start-open, #pause-all-open, #settings-open"),
    ).toHaveCount(3);
    expect(
      await rail
        .locator("#start-open, #pause-all-open, #settings-open")
        .evaluateAll((all) => all.map(({ id }) => id)),
    ).toEqual(["start-open", "pause-all-open", "settings-open"]);
    await page.locator("#sessions-open").click();
    await expect(foot(page).locator("#pause-all-question")).toBeVisible();
  });
});

test.describe("on the rail", () => {
  test.skip(({ isMobile }) => isMobile, "a phone has no rail");
  test.use({ viewport: RAIL_VIEWPORT, hasTouch: true });

  test("Pause all is the bars alone, and asks and reports in a panel beside them", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ turn: working });
    await allowPausing(page, [sid]);
    const sent = await takePauses(page, () => ({ json: EVERY_SENTENCE }));
    await page.goto(`/#${sid}`);

    const rail = page.locator("#sessions-rail");
    const opener = rail.locator("#pause-all-open");
    await expect(opener).toHaveAccessibleName("Pause all (1)");
    await expect(opener).toHaveText("");
    await useWideFont(page);

    const panel = rail.locator(".pause-all-panel");
    const expectBeside = async () => {
      await expect(panel).toBeInViewport({ ratio: 1 });
      expect((await rectangleOf(panel)).left).toBeGreaterThanOrEqual(
        (await rectangleOf(opener)).right,
      );
      for (const target of await panel.getByRole("button").all()) {
        await expectFits(target, panel, "a button");
        expect((await rectangleOf(target)).height).toBeGreaterThanOrEqual(44);
      }
    };
    await opener.click();
    await expect(question(page)).toBeFocused();
    await expectBeside();
    for (const around of ["#sessions", ".wrap", "html"])
      expect(
        await scrollOf(page.locator(around)),
        `the scroll of ${around}`,
      ).toMatchObject({ left: 0, top: 0 });
    await question(page)
      .getByRole("button", { name: "Pause", exact: true })
      .click();
    await expect(report(page).locator("p")).toHaveText(SENTENCES);
    await expectBeside();
    expect(sent).toEqual([{ force: false }]);
    await report(page).getByRole("button", { name: "Dismiss" }).click();
    await expect(panel).toHaveCount(0);
    await expect(opener).toBeFocused();
  });

  test("the arrow is below the bars, and a session tag chosen in the panel is paused", async ({
    page,
    board,
    sessions,
  }) => {
    const { sid } = await sessions.add({ turn: working });
    await giveTag(board, sid, "teal");
    await allowPausing(page, [sid]);
    const sent = await takePauses(page, () => ({ json: NOBODY }));
    await page.goto(`/#${sid}`);

    const rail = page.locator("#sessions-rail");
    const opener = rail.locator("#pause-all-open");
    await expect(opener).toHaveAccessibleName("Pause all (1)");
    const bars = await rectangleOf(opener);
    const below = await rectangleOf(rail.locator("#pause-target-open"));
    const around = await rectangleOf(rail);
    expect(below.top).toBeGreaterThanOrEqual(bars.bottom - 0.5);
    expect(below.left).toBeGreaterThanOrEqual(around.left - 0.5);
    expect(below.right).toBeLessThanOrEqual(around.right + 0.5);

    await arrow(page).click();
    const panel = rail.locator(".pause-all-panel");
    await expect(panel.locator("#pause-targets")).toBeInViewport({ ratio: 1 });
    await target(page, "Teal").click();
    await expect(panel).toHaveCount(0);
    await expect(arrow(page)).toBeFocused();
    await expect(opener).toHaveAccessibleName("Pause Teal (1)");
    await expect(opener.locator(".tag-square")).toBeVisible();

    await opener.click();
    await question(page)
      .getByRole("button", { name: "Pause", exact: true })
      .click();
    await expect(report(page).locator("p")).toHaveText([
      "No session tagged teal is working.",
    ]);
    expect(sent).toEqual([{ force: false, tag: "teal" }]);
  });
});
