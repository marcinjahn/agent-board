/* The foot of the open sessions list on the desk, which holds "Pause all" and the settings button. */

import type { Locator, Page } from "@playwright/test";

import { answerControls } from "./board-replies";
import { backToList } from "./navigation";
import { hold } from "./overview";
import { answerAddresses } from "./settings";
import { expectFittingStep } from "./support/fitting-step";
import { inkOf, rectangleOf, scrollOf } from "./support/geometry";
import { expect, test, testOnKeptSession } from "./support/test";
import { useWideFont } from "./support/wide-font";
import { giveTag } from "./tagged-sessions";

const working = { state: "working", minutes: 1 } as const;

const TABLET = { width: 1133, height: 744 };

const BOARD = /\/api\/board(?:\?|$)/;
const CONTROLS = /\/api\/session-controls$/;

const column = (page: Page) => page.locator("#sessions");
const head = (page: Page) => page.locator("#start-bar");
const list = (page: Page) => page.locator("#tabs");
const foot = (page: Page) => page.locator("#sessions-foot");
const pauseAll = (page: Page) => foot(page).locator("#pause-all-open");
const settings = (page: Page) => foot(page).locator("#settings-open");
const arrow = (page: Page) => foot(page).locator("#pause-target-open");
const warnings = (page: Page) => column(page).locator("#board-warnings");

/** Opens a session beside a sessions list of `width` px. */
async function openListOf(
  page: Page,
  sid: string,
  width: number,
): Promise<void> {
  /* With the terminal closed the list is never a rail. */
  await page.addInitScript((stored) => {
    /* An empty page has no storage. */
    if (location.protocol === "about:") return;
    localStorage.setItem("agent-board.sessions", stored);
    localStorage.setItem("agent-board.terminal", "closed");
  }, String(width));
  /* The address of the session alone would not load the page anew. */
  await page.goto("about:blank");
  await page.goto(`/#${sid}`);
  await expect
    .poll(async () => (await rectangleOf(column(page))).width)
    .toBe(width);
}

/** Has the browser remember `tag` as what Pause all pauses. */
async function rememberTarget(page: Page, tag: string): Promise<void> {
  await page.addInitScript((word) => {
    /* An empty page has no storage. */
    if (location.protocol === "about:") return;
    localStorage.setItem("agent-board.pause-target", word);
  }, tag);
}

/** Expects Pause all to show `words` between its drawings and its number of `count`, where "" is
    no word at all. */
async function expectSays(
  page: Page,
  words: string,
  count: number,
): Promise<void> {
  const button = pauseAll(page);
  await expect(
    button.locator(".pause-all-verb"),
    "the verb of Pause all",
  ).toBeVisible({ visible: words.startsWith("Pause") });
  await expect(
    button.locator(".pause-all-words"),
    "the words of Pause all",
  ).toBeVisible({ visible: words !== "" });
  await expect(button.getByText(`(${count})`)).toBeVisible();
}

/** Has every one of `added` take a pause, up to the number `count` answers when asked. */
async function answerPausable(
  page: Page,
  added: { sid: string }[],
  count: () => number = () => added.length,
): Promise<void> {
  await page.route(CONTROLS, (route) =>
    route.fulfill({
      json: {
        sessions: Object.fromEntries(
          added.slice(0, count()).map(({ sid }) => [sid, { pausable: true }]),
        ),
      },
    }),
  );
}

/** Expects what Pause all shows to stand whole on its button and on the settings button. While its
    main part is at its last step, `tightCut` px may be cut off that part. */
async function expectNothingCutOff(
  page: Page,
  { tightCut = 0.5 } = {},
): Promise<void> {
  const step = await pauseAll(page)
    .locator(".pause-all-face")
    .getAttribute("data-step");
  for (const [button, allowed] of [
    [pauseAll(page), step === "tight" ? tightCut : 0.5],
    [arrow(page), 0.5],
    [settings(page), 0.5],
  ] as const)
    expect(
      (await inkOf(button, button)).cutOff,
      "what is cut off a button",
    ).toBeLessThanOrEqual(allowed);
}

/** Expects the foot to end the column, with its buttons on one line of one height, Pause all and its
    arrow taking the room beside the settings button. */
async function expectFootTidy(page: Page): Promise<void> {
  const around = await rectangleOf(foot(page));
  const pause = await rectangleOf(pauseAll(page));
  const choose = await rectangleOf(arrow(page));
  const gear = await rectangleOf(settings(page));
  const message = JSON.stringify({ around, pause, choose, gear });
  expect(around.bottom, message).toBeCloseTo(
    (await rectangleOf(column(page))).bottom,
    0,
  );
  expect(pause.top, message).toBeCloseTo(gear.top, 1);
  expect(pause.height, message).toBeCloseTo(gear.height, 1);
  expect(gear.width, message).toBeCloseTo(gear.height, 1);
  expect(pause.left - around.left, message).toBeCloseTo(16, 0);
  expect(choose.top, message).toBeCloseTo(gear.top, 1);
  expect(choose.height, message).toBeCloseTo(gear.height, 1);
  expect(choose.left - pause.right, message).toBeCloseTo(1, 0);
  expect(gear.left - choose.right, message).toBeCloseTo(8, 0);
  expect(around.right - gear.right, message).toBeCloseTo(8, 0);
  expect(gear.top - around.top, message).toBeGreaterThanOrEqual(7.5);
  expect(around.bottom - gear.bottom, message).toBeGreaterThanOrEqual(7.5);
}

test.describe("on the desk", () => {
  test.skip(({ isMobile }) => isMobile, "a phone's list has a foot of its own");

  for (const { input, viewport, hasTouch } of [
    {
      input: "a mouse",
      viewport: { width: 1400, height: 900 },
      hasTouch: false,
    },
    { input: "a mouse", viewport: TABLET, hasTouch: false },
    { input: "a finger", viewport: TABLET, hasTouch: true },
  ])
    test.describe(`with ${input} at ${viewport.width} px`, () => {
      test.use({ viewport, hasTouch });

      testOnKeptSession(
        "Pause all and the settings button stand at the foot of the sessions, and not in their head",
        async ({ page, keptSession: { sid } }) => {
          await page.goto(`/#${sid}`);
          await expect(pauseAll(page)).toBeVisible();
          await expect(settings(page)).toBeVisible();
          await expect(head(page).getByRole("button")).toHaveText([
            "New session",
            "",
          ]);
          await expect(
            head(page).locator("#pause-all-open, #settings-open"),
          ).toHaveCount(0);
          await expectFootTidy(page);
        },
      );
    });

  for (const { controls, answer, tag } of [
    { controls: "come late", answer: { pausable: true }, tag: null },
    { controls: "are not there", answer: null, tag: null },
    { controls: "come late to a tag", answer: { pausable: true }, tag: "teal" },
  ])
    test(`no part of the sessions moves when the session controls ${controls}`, async ({
      page,
      sessions,
    }) => {
      const { sid } = await sessions.add({ turn: working });
      await answerControls(page, sid, answer);
      /* Asked before the answer above. */
      let release = () => {};
      const released = new Promise<void>((resolve) => (release = resolve));
      await page.route(CONTROLS, async (route) => {
        await released;
        await route.fallback();
      });
      if (tag) await rememberTarget(page, tag);
      const words = tag ? "Pause Teal" : "Pause all";
      await page.goto(`/#${sid}`);
      const row = list(page).locator(".tab").first();
      await expect(row).toBeVisible();
      await expect(settings(page)).toBeVisible();
      await expect(pauseAll(page)).toHaveAccessibleName(words);
      await expect(pauseAll(page)).toHaveAttribute("aria-disabled", "true");
      const boxes = () =>
        Promise.all(
          [head(page), list(page), row, foot(page), settings(page)].map(
            rectangleOf,
          ),
        );
      const before = await boxes();

      const answered = page.waitForResponse(CONTROLS);
      release();
      await (await answered).finished();

      if (answer)
        await expect(pauseAll(page)).toHaveAccessibleName(
          `${words} (${tag ? 0 : 1})`,
        );
      else await expect(pauseAll(page)).toHaveCount(0);
      expect(await boxes()).toEqual(before);
    });

  for (const warned of [false, true]) {
    const expectAtLowerEdge = async (page: Page) => {
      await expect(list(page)).toBeHidden();
      await expect(settings(page)).toBeVisible();
      await expect(warnings(page)).toBeVisible({ visible: warned });
      const box = await rectangleOf(foot(page));
      expect(box.bottom).toBeCloseTo(
        (await rectangleOf(column(page))).bottom,
        0,
      );
      if (warned)
        expect((await rectangleOf(warnings(page))).bottom).toBeCloseTo(
          box.top,
          0,
        );
      return box;
    };

    test.describe(`${warned ? "below a warning" : "without a warning"}`, () => {
      test.beforeEach(({ page }) =>
        answerAddresses(page, { wildcardConfigured: warned }),
      );

      test("the foot is at the lower edge while the board is read, and stays there with the list", async ({
        page,
        sessions,
      }) => {
        const { sid } = await sessions.add();
        const release = await hold(page, BOARD);
        await page.goto(`/#${sid}`);
        const before = await expectAtLowerEdge(page);

        release();

        await expect(list(page)).toBeVisible();
        await expect(pauseAll(page)).toBeVisible();
        expect(await rectangleOf(foot(page))).toEqual(before);
      });

      test("the foot is at the lower edge of a board that does not answer", async ({
        page,
      }) => {
        await page.route(BOARD, (route) =>
          route.fulfill({ status: 500, json: { error: "out of order" } }),
        );
        const answered = page.waitForResponse(BOARD);
        await page.goto("/");
        await (await answered).finished();
        await expectAtLowerEdge(page);
      });

      test("the foot is at the lower edge of a board without a session", async ({
        page,
      }) => {
        await page.goto("/");
        await expect(page.locator("#app")).toContainText(
          "No sessions on this board yet",
        );
        await expectAtLowerEdge(page);
      });
    });
  }

  testOnKeptSession(
    "the buttons of the foot stand above the safe area of the screen",
    async ({ page, keptSession: { sid } }) => {
      await page.goto(`/#${sid}`);
      await expect(pauseAll(page)).toBeVisible();
      const below = async () =>
        (await rectangleOf(column(page))).bottom -
        (await rectangleOf(settings(page))).bottom;
      const own = await below();

      const devtools = await page.context().newCDPSession(page);
      await devtools.send("Emulation.setSafeAreaInsetsOverride", {
        insets: { bottom: 34 },
      });

      await expect.poll(below).toBeCloseTo(own + 34, 1);
      expect((await rectangleOf(pauseAll(page))).bottom).toBeCloseTo(
        (await rectangleOf(settings(page))).bottom,
        1,
      );
    },
  );

  test("a long list scrolls between the head and the foot", async ({
    page,
    sessions,
  }) => {
    await page.setViewportSize(TABLET);
    const added = await sessions.addAll(Array.from({ length: 24 }, () => ({})));
    await page.goto(`/#${added[0].sid}`);
    const rows = list(page).locator(".tab");
    await expect(rows).toHaveCount(added.length);
    await expect(pauseAll(page)).toBeVisible();
    const line = page.locator("#tabs-more");
    await expect(line).toBeVisible();
    const box = await rectangleOf(foot(page));
    const listed = await rectangleOf(list(page));
    expect(listed.top).toBeCloseTo((await rectangleOf(head(page))).bottom, 0);
    expect(listed.bottom).toBeLessThanOrEqual(box.top + 0.5);
    expect((await rectangleOf(line)).bottom).toBeCloseTo(listed.bottom, 0);

    const { height, visibleHeight } = await scrollOf(list(page));
    expect(height).toBeGreaterThan(visibleHeight);
    for (const part of [0.5, 1]) {
      await list(page).evaluate((element, part) => {
        element.scrollTop =
          (element.scrollHeight - element.clientHeight) * part;
      }, part);
      expect(await rectangleOf(foot(page))).toEqual(box);
    }
    await expect(rows.last()).toBeInViewport({ ratio: 1 });
    expect((await rectangleOf(rows.last())).bottom).toBeLessThanOrEqual(
      box.top + 0.5,
    );
    expect(await scrollOf(column(page))).toMatchObject({ top: 0 });
  });

  for (const { input, hasTouch } of [
    { input: "a mouse", hasTouch: false },
    { input: "a finger", hasTouch: true },
  ])
    test.describe(`with ${input}`, () => {
      test.use({ viewport: TABLET, hasTouch });

      /* What shows in the page's own font and in a wide one. The page's own font is the machine's,
         so `own` is null where its width decides the words. */
      for (const { width, tag, own, wide } of [
        {
          width: 184,
          tag: null,
          own: hasTouch ? "" : "All",
          wide: hasTouch ? "" : "All",
        },
        {
          width: 236,
          tag: null,
          own: hasTouch ? null : "Pause all",
          wide: hasTouch ? "All" : "Pause all",
        },
        { width: 360, tag: null, own: "Pause all", wide: "Pause all" },
        {
          width: 184,
          tag: "teal" as const,
          own: hasTouch ? "" : null,
          wide: "",
        },
        {
          width: 236,
          tag: "teal" as const,
          own: hasTouch ? "Teal" : null,
          wide: "Teal",
        },
        {
          width: 360,
          tag: "teal" as const,
          own: "Pause Teal",
          wide: "Pause Teal",
        },
      ])
        test(`in a list of ${width} px Pause ${tag ?? "all"} says what fits beside its number`, async ({
          page,
          board,
          sessions,
        }) => {
          const { sid } = await sessions.add({ turn: working });
          await answerControls(page, sid, { pausable: true });
          if (tag) {
            await giveTag(board, sid, tag);
            await rememberTarget(page, tag);
          }
          const name = tag ? "Pause Teal (1)" : "Pause all (1)";
          await openListOf(page, sid, width);

          for (const { font, fixed } of [
            { font: "the page's own font", fixed: own },
            { font: "a wide font", fixed: wide },
          ]) {
            if (font === "a wide font") await useWideFont(page);
            await test.step(`in ${font}`, async () => {
              await expect(pauseAll(page)).toHaveAccessibleName(name);
              await expect(pauseAll(page)).toHaveAttribute("title", name);
              if (tag)
                await expect(
                  pauseAll(page).locator(".tag-square"),
                ).toBeVisible();
              const words =
                fixed ??
                (await expectFittingStep(pauseAll(page), tag ? "Teal" : "all"));
              await expectSays(page, words, 1);
              await expectFootTidy(page);
              await expectNothingCutOff(page);
              if (words) return;
              const around = await rectangleOf(pauseAll(page));
              const bars = await rectangleOf(pauseAll(page).locator(".icon"));
              const number = await rectangleOf(pauseAll(page).getByText("(1)"));
              expect(
                (bars.left + number.right) / 2,
                "the middle of the bars and the number",
              ).toBeCloseTo((around.left + around.right) / 2, 0);
            });
          }
        });

      test("in a list of 236 px Pause all says what fits of every session tag", async ({
        page,
        sessions,
      }) => {
        const { sid } = await sessions.add({ turn: working });
        await answerControls(page, sid, { pausable: true });
        await openListOf(page, sid, 236);

        for (const tag of ["Sky", "Teal", "Lime", "Pink", "Purple"])
          await test.step(tag, async () => {
            await arrow(page).click();
            await foot(page)
              .getByRole("radio", { name: new RegExp(`^${tag}`) })
              .click();
            await expect(pauseAll(page)).toHaveAccessibleName(
              `Pause ${tag} (0)`,
            );
            const words = await expectFittingStep(pauseAll(page), tag);
            await expectSays(page, words, 0);
            await expectFootTidy(page);
            await expectNothingCutOff(page);
          });
      });

      test("a number that grows to two digits moves nothing on Pause all", async ({
        page,
        sessions,
      }) => {
        const added = await sessions.addAll(
          Array.from({ length: 10 }, () => ({ turn: working })),
        );
        let count = 9;
        await answerPausable(page, added, () => count);

        for (const width of [184, 236, 360])
          await test.step(`in a list of ${width} px`, async () => {
            const drawn = async (atWork: number) => {
              count = atWork;
              await openListOf(page, added[0].sid, width);
              await expect(pauseAll(page)).toHaveAccessibleName(
                `Pause all (${atWork})`,
              );
              return Promise.all(
                [".icon", ".pause-all-number"].map((part) =>
                  rectangleOf(pauseAll(page).locator(part)),
                ),
              );
            };
            expect(await drawn(10)).toEqual(await drawn(9));
          });
      });

      test("the question and the report end 12 px above the buttons", async ({
        page,
        sessions,
      }) => {
        const { sid, title } = await sessions.add({ turn: working });
        await answerControls(page, sid, { pausable: true });
        await page.route("**/api/pauses", (route) =>
          route.fulfill({
            json: {
              asked: [{ sid, title }],
              held: [],
              notReached: [],
              leftAlone: {
                idle: 0,
                alreadyPaused: 0,
                cannotBePaused: 0,
                starting: 0,
              },
            },
          }),
        );
        await page.goto(`/#${sid}`);
        const expectAbove = async (last: Locator) => {
          await expect(last).toBeVisible();
          const { bottom } = await rectangleOf(last);
          expect((await rectangleOf(pauseAll(page))).top - bottom).toBeCloseTo(
            12,
            0,
          );
        };

        await pauseAll(page).click();
        const question = foot(page).locator("#pause-all-question");
        await expectAbove(question.locator("p").last());
        await question
          .getByRole("button", { name: "Pause", exact: true })
          .click();
        await expectAbove(foot(page).getByRole("button", { name: "Dismiss" }));
      });
    });

  test.describe("with a finger", () => {
    test.use({ viewport: TABLET, hasTouch: true });

    test("in a wide font Pause all says what fits beside a number of three digits", async ({
      page,
      sessions,
    }) => {
      const added = await sessions.addAll(
        Array.from({ length: 100 }, () => ({ turn: working })),
      );
      await answerPausable(page, added);

      for (const { width, words } of [
        { width: 265, words: "Pause all" },
        { width: 236, words: "All" },
        { width: 184, words: "" },
      ])
        await test.step(`in a list of ${width} px`, async () => {
          await openListOf(page, added[0].sid, width);
          await useWideFont(page);
          await expect(pauseAll(page)).toHaveAccessibleName("Pause all (100)");
          await expectSays(page, words, 100);
          await expectFootTidy(page);
          await expectNothingCutOff(page);
        });
    });

    test("in the narrowest list a session tag and a number of three digits stand whole on one line", async ({
      page,
      board,
      sessions,
    }) => {
      const added = await sessions.addAll(
        Array.from({ length: 100 }, () => ({ turn: working })),
      );
      for (const { sid } of added) await giveTag(board, sid, "teal");
      await answerPausable(page, added);
      await rememberTarget(page, "teal");
      await openListOf(page, added[0].sid, 184);

      await expect(pauseAll(page)).toHaveAccessibleName("Pause Teal (100)");
      await expectSays(page, "", 100);
      const number = pauseAll(page).getByText("(100)");
      expect(
        await number.evaluate((element) => {
          const text = document.createRange();
          text.selectNodeContents(element);
          return text.getClientRects().length;
        }),
        "the lines of the number",
      ).toBe(1);
      await expectFootTidy(page);
      /* In a wide font such as DejaVu Sans, these are wider than the part even at its last step,
         which has nothing left to leave out. */
      await expectNothingCutOff(page, { tightCut: 2.5 });
    });
  });
});

testOnKeptSession(
  "on a phone the list has no foot but its own, with the buttons that start a session and pause sessions",
  async ({ page, isMobile, keptSession: { sid } }) => {
    test.skip(!isMobile, "the desk's list has the sessions foot");
    await page.goto(`/#${sid}`);
    await backToList(page);
    const buttons = page.locator("#list-foot").getByRole("button");
    await expect(buttons).toHaveCount(3);
    await expect(buttons.first()).toHaveAttribute("id", "start-open");
    await expect(buttons.nth(1)).toHaveAttribute("id", "pause-all-open");
    await expect(buttons.last()).toHaveAttribute("id", "pause-target-open");
    await expect(foot(page)).toHaveCount(0);
  },
);
