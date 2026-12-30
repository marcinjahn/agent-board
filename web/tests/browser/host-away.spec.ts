/* What the page shows and refuses while its host does not answer. */

import type { Page } from "@playwright/test";

import { openAgain, openFirst } from "./kept-page";
import { openItem, poll, rowOf } from "./overview";
import { rectangleOf } from "./support/geometry";
import { expectBuild } from "./support/stand-in-host";
import { expect, testOnStandInHost as test } from "./support/test";

const ITEMS = {
  "loan-period": { kind: "decision", title: "How long is a loan?" },
};

const START_COMMAND = "systemctl --user start agent-board.service";

const BOARD_READS = /^\/api\/board$/;

/** The page's one line on its host: the note above a desk's lists, or a line of the phone's bar. */
const awayLine = (page: Page, isMobile: boolean) =>
  page.locator(isMobile ? "#bar-note" : "#note");

const awayWords = (isMobile: boolean) =>
  isMobile ? "Reconnecting…" : START_COMMAND;

async function expectReached(page: Page, isMobile: boolean): Promise<void> {
  if (isMobile) await expect(page.locator("#phone-bar")).toBeVisible();
  await expect(page.getByText(awayWords(isMobile))).toHaveCount(0);
}

test("an open without the host shows the board last read, and how old it is, until the host answers", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ items: ITEMS });
  await (await openFirst(context)).page.close();
  await context.clock.fastForward("05:00");
  host.stop();

  const { page, loads } = await openAgain(context, `/#${sid}`);

  await expectBuild(page, "first");
  await expect(rowOf(page, "loan-period")).toBeVisible();
  const age = page.getByText("Last read 5 min ago");
  await expect(age).toBeVisible();
  await expect(awayLine(page, isMobile)).toContainText(awayWords(isMobile));

  if (isMobile) {
    await page.locator("#sessions-back").click();
    await expect(page.locator("#bar-away")).toHaveText(
      "Reconnecting… · Last read 5 min ago",
    );
    await page.locator(`[id="tab-${sid}"]`).click();
    await expect(rowOf(page, "loan-period")).toBeVisible();
  }

  host.start();
  await poll(page);

  await expectReached(page, isMobile);
  await expect(age).toHaveCount(0);
  await expect(rowOf(page, "loan-period")).toBeVisible();
  expect(loads()).toBe(1);
});

for (const size of [
  { width: 1133, height: 744 },
  { width: 1400, height: 900 },
])
  test.describe(`a desk of ${size.width}x${size.height}`, () => {
    test.skip(({ isMobile }) => isMobile, "a desk's layout");
    test.use({ viewport: size });

    const pauseAll = (page: Page) => page.locator("#pause-all-open");

    test("keeps everything in its place when the first read replaces the kept board", async ({
      context,
      host,
      sessions,
    }) => {
      const { sid } = await sessions.add({
        items: ITEMS,
        turn: { state: "working", minutes: 1 },
      });
      const first = await openFirst(context, `/#${sid}`);
      await expect(pauseAll(first.page)).toHaveAccessibleName(/\(\d+\)$/);
      await first.page.close();
      const release = host.hold(BOARD_READS);

      const { page } = await openAgain(context, `/#${sid}`);
      const boxes = async () => ({
        pauseAll: await rectangleOf(pauseAll(page)),
        pauseAllWords: await rectangleOf(
          pauseAll(page).locator(".pause-all-words"),
        ),
        search: await rectangleOf(
          page.locator('.search input[type="search"]').first(),
        ),
        list: await rectangleOf(page.locator("#tabs")),
        items: await rectangleOf(rowOf(page, "loan-period")),
      });
      await expect(page.locator(".state-age")).toBeVisible();
      await expect(pauseAll(page)).toHaveAccessibleName("Pause all");
      await expect(pauseAll(page)).toHaveAttribute("aria-disabled", "true");
      const before = await boxes();

      release();
      await expect(pauseAll(page)).toHaveAccessibleName(/\(\d+\)$/);
      await expect(page.locator(".state-age")).toHaveCount(0);
      expect(await boxes()).toEqual(before);
    });

    test("has Pause all on its rail from the kept board on", async ({
      context,
      host,
      sessions,
    }) => {
      const { sid } = await sessions.add({
        turn: { state: "working", minutes: 1 },
      });
      const first = await openFirst(context, `/#${sid}`);
      const onRail = (page: Page) =>
        page.locator("#sessions-rail #pause-all-open");
      await expect(pauseAll(first.page)).toHaveAccessibleName(/\(\d+\)$/);
      if (!(await onRail(first.page).isVisible()))
        await first.page.locator("#sessions-close").click();
      await expect(onRail(first.page)).toBeVisible();
      await first.page.close();
      const release = host.hold(BOARD_READS);

      const { page } = await openAgain(context, `/#${sid}`);
      await expect(onRail(page)).toHaveAccessibleName("Pause all");
      await expect(onRail(page)).toHaveAttribute("aria-disabled", "true");
      const before = await rectangleOf(onRail(page));

      release();
      await expect(onRail(page)).toHaveAccessibleName(/\(\d+\)$/);
      expect(await rectangleOf(onRail(page))).toEqual(before);
    });

    test("ends without Pause all where the server knows no session controls", async ({
      context,
      host,
      sessions,
    }) => {
      const { sid } = await sessions.add();
      await context.route("**/api/session-controls", (route) =>
        route.fulfill({ status: 404, json: { error: "not found" } }),
      );
      await (await openFirst(context, `/#${sid}`)).page.close();
      const release = host.hold(BOARD_READS);

      const { page } = await openAgain(context, `/#${sid}`);
      await expect(pauseAll(page)).toHaveAccessibleName("Pause all");

      release();
      await expect(pauseAll(page)).toHaveCount(0);
    });

    test("says in the terminal's place that the board is read, and that the host is not reached once that fails", async ({
      context,
      host,
      sessions,
    }) => {
      const { sid } = await sessions.add();
      await (await openFirst(context, `/#${sid}/control`)).page.close();
      const release = host.hold(BOARD_READS);

      const { page } = await openAgain(context, `/#${sid}/control`);
      const hint = page.locator("#control-hint");
      await expect(hint).toHaveText("The board is being read.");

      host.stop();
      await expect(hint).toHaveText("The host is not reached.");
      release();
    });

    test("has the age of the kept board on the line of the state, however narrow that is", async ({
      context,
      host,
      sessions,
    }) => {
      const { sid } = await sessions.add({
        turn: { state: "working", minutes: 1 },
      });
      await (await openFirst(context, `/#${sid}`)).page.close();
      await context.clock.fastForward("05:00");
      host.stop();

      const { page } = await openAgain(context, `/#${sid}`);
      const age = page.locator(".state-age");
      await expect(age).toHaveText("Last read 5 min ago");
      await expect(age).toHaveAttribute("title", /^Last read 5\smin\sago$/);

      const measured = await page.locator(".state-line").evaluate((line) => {
        const age = line.querySelector<HTMLElement>(".state-age")!;
        const heightsAdded = new Set<number>();
        let whole = 0;
        let cut = 0;
        let cutWithRoomLeft = 0;
        for (let width = 600; width >= 40; width -= 4) {
          line.style.width = `${width}px`;
          const { height, right } = line.getBoundingClientRect();
          if (age.scrollWidth <= age.clientWidth) whole++;
          else {
            cut++;
            if (right - age.getBoundingClientRect().right > 1)
              cutWithRoomLeft++;
          }
          age.style.display = "none";
          heightsAdded.add(height - line.getBoundingClientRect().height);
          age.style.display = "";
        }
        return {
          whole: whole > 0,
          cut: cut > 0,
          cutWithRoomLeft,
          heightsAdded: [...heightsAdded],
        };
      });
      expect(measured).toEqual({
        whole: true,
        cut: true,
        cutWithRoomLeft: 0,
        heightsAdded: [0],
      });
      await expect(age).toHaveCSS("text-overflow", "ellipsis");
    });
  });

test("the command that starts the server stands on one line at 1400x900, and breaks only where it is wider than the line", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "the note is a desk's");
  const { sid } = await sessions.add();
  await (await openFirst(context, `/#${sid}`)).page.close();
  host.stop();

  const { page } = await openAgain(context, `/#${sid}`);
  await page.setViewportSize({ width: 1400, height: 900 });
  const command = page.locator("#note code");
  await expect(command).toHaveText(START_COMMAND);
  // The note is narrowed step by step, so that the end of a line passes through every place in the
  // command, whatever the font.
  const measured = await command.evaluate((code) => {
    const note = code.closest<HTMLElement>("#note")!;
    const words = document.createRange();
    words.selectNodeContents(code);
    const lines = () =>
      new Set([...words.getClientRects()].map(({ top }) => top)).size;
    const atFirst = lines();
    const holder = code.parentElement!;
    holder.style.whiteSpace = "nowrap";
    const whole = words.getBoundingClientRect().width;
    holder.style.whiteSpace = "";
    const whileItFits = new Set<number>();
    let width = note.getBoundingClientRect().width;
    for (; width > 0; width -= 4) {
      note.style.width = `${width}px`;
      if (holder.getBoundingClientRect().width < whole) break;
      whileItFits.add(lines());
    }
    note.style.width = `${width - 40}px`;
    return {
      atFirst,
      whileItFits: [...whileItFits],
      breaksWhereTooWide: lines() > 1,
      reachesOut:
        code.getBoundingClientRect().right > note.getBoundingClientRect().right,
    };
  });
  expect(measured).toEqual({
    atFirst: 1,
    whileItFits: [1],
    breaksWhereTooWide: true,
    reachesOut: false,
  });
});

for (const { what, leave } of [
  { what: "is stopped", leave: "stop" },
  { what: "has a proxy that answers for it", leave: "answerBadGateway" },
] as const)
  test(`the page says that its host ${what} for as long as that lasts`, async ({
    context,
    host,
    sessions,
    isMobile,
  }) => {
    const { sid } = await sessions.add({ items: ITEMS });
    const { page } = await openFirst(context, `/#${sid}`);
    await expect(rowOf(page, "loan-period")).toBeVisible();
    await expectReached(page, isMobile);

    for (let round = 0; round < 2; round++) {
      host[leave]();
      await poll(page);
      await expect(awayLine(page, isMobile)).toContainText(awayWords(isMobile));
      await expect(rowOf(page, "loan-period")).toBeVisible();

      host.start();
      await poll(page);
      await expectReached(page, isMobile);
    }
  });

test("a host that takes the question for the board and never answers counts as away after ten seconds", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ items: ITEMS });
  const { page } = await openFirst(context, `/#${sid}`);
  await expect(rowOf(page, "loan-period")).toBeVisible();
  const release = host.hold(BOARD_READS);
  const asked = page.waitForRequest(/\/api\/board(\?|$)/);
  await poll(page);
  await asked;

  await page.clock.runFor(7900);
  await expectReached(page, isMobile);
  await page.clock.runFor(2100);
  await expect(awayLine(page, isMobile)).toContainText(awayWords(isMobile));

  release();
  await poll(page);
  await expectReached(page, isMobile);
});

test("a write is refused at once while the host is away, and works without a reload once it is back", async ({
  board,
  context,
  host,
  sessions,
}) => {
  const { sid } = await sessions.add({ items: ITEMS });
  const { page, loads } = await openFirst(context, `/#${sid}`);
  const writes: string[] = [];
  page.on("request", (request) => {
    if (request.method() !== "GET" && request.url().endsWith("/user"))
      writes.push(request.url());
  });
  const sheet = await openItem(page, "loan-period");
  const answer = sheet.getByRole("textbox", { name: "Your answer" });
  await answer.fill("Five weeks");
  const save = sheet.getByRole("button", { name: "Save answer" });
  await expect(save).toBeEnabled();

  host.stop();
  await poll(page);
  await expect(save).toBeDisabled();
  await expect(save).toHaveAccessibleDescription("The host is not reached.");
  await save.click({ force: true });
  await expect(sheet).toBeVisible();
  await expect(answer).toHaveValue("Five weeks");
  expect(writes).toEqual([]);

  host.start();
  await poll(page);
  await expect(save).toBeEnabled();
  await save.click();

  await expect(sheet).toBeHidden();
  await poll(page);
  await page.locator("#finished-items-toggle").click();
  await openItem(page, "loan-period");
  await expect(sheet).toContainText("Your answer: Five weeks");
  const stored = await board.request(`api/sessions/${sid}`);
  expect(JSON.stringify(stored)).toContain('"answer":"Five weeks"');
  expect(writes).toHaveLength(1);
  expect(loads()).toBe(1);
});
