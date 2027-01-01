/* What the page shows and refuses while its host does not answer. */

import type { BrowserContext, Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { leaveControl, openControl, runUntil } from "./control-view";
import { expectHeld, openAgain, openFirst } from "./kept-page";
import {
  closeMessageBox,
  expectBoxOpen,
  messageButton,
  openMessageBox,
} from "./message-button";
import { openItem, overviewFoot, poll, rowOf } from "./overview";
import { PhoneKeyboard } from "./phone-keyboard";
import { rectangleOf } from "./support/geometry";
import { expectBuild, type StandInHost } from "./support/stand-in-host";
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

for (const { howLong, age } of [
  { howLong: "05:00", age: "Last read 5 min ago" },
  { howLong: "59:00", age: "Last read 59 min ago" },
])
  test(`a phone that is 375 wide says whole that the board was "${age}", in both of its bars`, async ({
    context,
    host,
    sessions,
    isMobile,
  }) => {
    test.skip(!isMobile, "a phone's bars");
    const { sid } = await sessions.add({ items: ITEMS });
    await (await openFirst(context)).page.close();
    await context.clock.fastForward(howLong);
    host.stop();

    const { page } = await openAgain(context, `/#${sid}`);
    await page.setViewportSize({ width: 375, height: 667 });
    const words = `Reconnecting… · ${age}`;
    await expect(page.locator("#bar-note")).toHaveText(words);
    await expectWholeAge(page.locator("#bar-note"));

    await page.locator("#sessions-back").click();
    await expect(page.locator("#bar-away")).toHaveText(words);
    await expectWholeAge(page.locator("#bar-away"));
  });

/** Narrows a line of the phone's bar until its age alone has no room. */
async function expectWholeAge(line: Locator): Promise<void> {
  const { asItIs, narrowed } = await line.evaluate((line) => {
    const words = line.querySelector<HTMLElement>(".away-words")!;
    const age = line.querySelector<HTMLElement>(".away-age")!;
    const standing = () => {
      const [outer, inner] = [line, age].map((element) =>
        element.getBoundingClientRect(),
      );
      return {
        ageIsWhole:
          age.scrollWidth <= age.clientWidth &&
          inner.left >= outer.left - 0.5 &&
          inner.right <= outer.right + 0.5,
        wordsAreCut: words.scrollWidth > words.clientWidth,
        height: outer.height,
      };
    };
    const asItIs = standing();
    const narrowed = [];
    line.style.flex = "none";
    const least = Math.ceil(age.getBoundingClientRect().width);
    for (let width = least + 100; width >= least; width -= 4) {
      line.style.width = `${width}px`;
      narrowed.push(standing());
    }
    line.removeAttribute("style");
    return { asItIs, narrowed };
  });
  expect(asItIs.ageIsWhole).toBe(true);
  expect(narrowed.filter(({ ageIsWhole }) => !ageIsWhole)).toEqual([]);
  expect(narrowed.at(-1)!.wordsAreCut).toBe(true);
  expect(new Set(narrowed.map(({ height }) => height))).toEqual(
    new Set([asItIs.height]),
  );
}

const minutesAgo = (minutes: number) =>
  new Date(Date.now() - minutes * 60_000).toISOString();

const LONG_STOP =
  "Your turn: the last turn stopped on an error: the API had an error or was overloaded";

/* The page's clock runs ahead of the board's, so near midnight the pause is told with its day. */
const PAUSED_SINCE = /^Paused since (\d{1,2} [A-Z][a-z]+ )?\d{1,2}:\d\d$/;

/** Sessions on a desk: what their header says over the kept board and after the first read. */
const STATES = [
  {
    what: "a working session",
    fields: () => ({
      derivedState: { state: "working", since: minutesAgo(1) },
    }),
    kept: "Claude is working",
    read: "Claude is working for 6 min",
    isLong: false,
    followed: false,
  },
  {
    what: "a stop on an error with its reason",
    fields: () => ({
      derivedState: {
        state: "your_turn",
        since: minutesAgo(1),
        reason: "error",
        errorKind: "server_error",
      },
    }),
    kept: LONG_STOP,
    read: `${LONG_STOP}, stopped 6 min ago`,
    isLong: true,
    followed: false,
  },
  {
    what: "a paused session with its button",
    fields: () => ({
      pause: {
        state: "paused",
        forced: false,
        words: "Paused",
        askedAt: minutesAgo(1),
        pausedAt: minutesAgo(1),
      },
    }),
    kept: PAUSED_SINCE,
    read: PAUSED_SINCE,
    isLong: false,
    followed: true,
    /* Short words and the age are wider than the words with their times: where the line has room for
       both, the button stands after them, a few pixels from its place after the read. */
    shift: 16,
  },
  {
    what: "a working session that an answer was not delivered to",
    fields: () => ({
      derivedState: { state: "working", since: minutesAgo(1) },
      items: [
        {
          id: "loan-period",
          ...ITEMS["loan-period"],
          user: { answer: "Four weeks" },
          pending: true,
          typed: "failed",
        },
      ],
    }),
    kept: "Claude is working",
    read: "Claude is working for 6 min",
    isLong: false,
    followed: true,
  },
  {
    what: "a stop on an error that an answer was not delivered to",
    fields: () => ({
      derivedState: {
        state: "your_turn",
        since: minutesAgo(1),
        reason: "error",
        errorKind: "server_error",
      },
      items: [
        {
          id: "loan-period",
          ...ITEMS["loan-period"],
          user: { answer: "Four weeks" },
          pending: true,
          typed: "failed",
        },
      ],
    }),
    kept: LONG_STOP,
    read: `${LONG_STOP}, stopped 6 min ago`,
    isLong: true,
    followed: true,
  },
];

/** Changes one session in every answer of the server about the board. */
async function answerWith(
  context: BrowserContext,
  sid: string,
  fields: Record<string, unknown>,
): Promise<void> {
  const replies = await BoardReplies.of(context);
  replies.change((reply) => changeSession(reply, sid, fields));
}

test("a phone says a pause under its bar without a running time until the first read, which moves nothing", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "a phone's header");
  const { sid } = await sessions.add({ items: ITEMS });
  await answerWith(context, sid, {
    pause: {
      state: "pausing",
      forced: false,
      words: "Pausing after this turn",
      askedAt: minutesAgo(1),
    },
  });
  await (await openFirst(context, `/#${sid}`)).page.close();
  await context.clock.fastForward("05:00");
  const release = host.hold(BOARD_READS);

  const { page } = await openAgain(context, `/#${sid}`);
  const said = page.locator("#session .state-label .visually-hidden");
  await expect(said).toHaveText("Pausing after this turn");
  const below = () => rectangleOf(rowOf(page, "loan-period"));
  const before = await below();

  release();
  await expect(said).toHaveText("Pausing after this turn for 6 min");
  expect(await below()).toEqual(before);
});

/** From wider than any state of these cases down to less than the age. */
const WIDTHS = Array.from({ length: 241 }, (_, step) => 1000 - 4 * step);

/**
 * How the header's line of the state stands as it is, and then at each of the widths, of which the
 * first has room for the whole age.
 */
const standingsOver = (page: Page, widths: number[]) =>
  page.locator("#session .state-line").evaluate((line, widths) => {
    const age = line.querySelector<HTMLElement>(".state-age");
    const words = line.querySelector<HTMLElement>(".cut-parts");
    line.style.width = `${widths[0]}px`;
    const whole = age?.getBoundingClientRect();
    line.style.width = "";
    const standing = () => {
      const outer = line.getBoundingClientRect();
      const inner = age?.getBoundingClientRect();
      return {
        width: outer.width,
        height: outer.height,
        ageFits: !!whole && whole.width <= outer.width,
        ageIsWhole:
          !!age &&
          !!inner &&
          !!whole &&
          age.scrollWidth <= age.clientWidth &&
          Math.abs(inner.width - whole.width) < 0.5 &&
          Math.abs(inner.height - whole.height) < 0.5 &&
          inner.left >= outer.left - 0.5 &&
          inner.right <= outer.right + 0.5,
        wordsAreCut: !!words && words.scrollHeight > words.clientHeight,
      };
    };
    const standings = [standing()];
    for (const width of widths) {
      line.style.width = `${width}px`;
      standings.push(standing());
    }
    line.style.width = "";
    return standings;
  }, widths);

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
      /* Nothing is shown as at work, which would set its mark breathing. */
      const atWork = page.locator(".grouped-mark[data-working]");
      await expect(atWork).toHaveCount(0);
      const before = await boxes();

      release();
      await expect(pauseAll(page)).toHaveAccessibleName(/\(\d+\)$/);
      await expect(page.locator(".state-age")).toHaveCount(0);
      await expect(atWork.first()).toBeAttached();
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

    for (const { what, fields, kept, read, isLong } of STATES)
      test(`has the whole age of the kept board beside ${what}, which has no running time until the first read`, async ({
        context,
        host,
        sessions,
      }) => {
        const { sid } = await sessions.add({ items: ITEMS });
        await answerWith(context, sid, fields());
        await (await openFirst(context, `/#${sid}`)).page.close();
        await context.clock.fastForward("05:00");
        const release = host.hold(BOARD_READS);

        const { page } = await openAgain(context, `/#${sid}`);
        const age = page.locator(".state-age");
        const words = page.locator("#session .cut-parts");
        await expect(age).toHaveText("Last read 5 min ago");
        await expect(words).toHaveText(kept);
        await expect(words).toHaveAttribute("title", kept);
        const below = () => rectangleOf(rowOf(page, "loan-period"));
        const before = await below();
        const over = await standingsOver(page, WIDTHS);
        expect(over[0].ageIsWhole).toBe(true);
        if (isLong) expect(over[0].wordsAreCut).toBe(true);

        release();
        await expect(age).toHaveCount(0);
        await expect(
          page.locator("#session .state-label .visually-hidden"),
        ).toHaveText(read);
        expect(await below()).toEqual(before);

        const after = await standingsOver(page, WIDTHS);
        expect(over.map(({ height }) => height)).toEqual(
          after.map(({ height }) => height),
        );
        const withRoom = over.filter(({ ageFits }) => ageFits);
        expect(withRoom.filter(({ ageIsWhole }) => !ageIsWhole)).toEqual([]);
        expect(withRoom.some(({ wordsAreCut }) => wordsAreCut)).toBe(true);
        expect(over.some(({ ageFits }) => !ageFits)).toBe(true);
      });

    for (const { what, fields, shift = 1 } of STATES.filter(
      ({ followed }) => followed,
    ))
      test(`keeps what follows the state of ${what} in its place at the first read`, async ({
        context,
        host,
        sessions,
      }) => {
        const { sid } = await sessions.add({ items: ITEMS });
        await answerWith(context, sid, fields());
        await (await openFirst(context, `/#${sid}`)).page.close();
        await context.clock.fastForward("05:00");
        const release = host.hold(BOARD_READS);

        const { page } = await openAgain(context, `/#${sid}`);
        const follower = page
          .locator("#session .state-line")
          .locator(".head-trouble, #head-resume");
        await expect(page.locator(".state-age")).toBeVisible();
        const before = await rectangleOf(follower);
        const age = await rectangleOf(page.locator(".state-age"));
        expect(
          age.right <= before.left || age.bottom <= before.top,
          "the age stands clear of what follows",
        ).toBe(true);

        release();
        await expect(page.locator(".state-age")).toHaveCount(0);
        const after = await rectangleOf(follower);
        expect(Math.abs(after.left - before.left)).toBeLessThan(shift);
        expect(Math.abs(after.top - before.top)).toBeLessThan(1);
      });

    test("breaks the command that starts the server at most between its arguments, and gives it whole to a copy", async ({
      context,
      host,
      sessions,
    }) => {
      const { sid } = await sessions.add();
      const { page, command } = await openAwayNote(context, host, sid);

      const standing = await standingOf(command);
      expect(standing).toMatchObject({ broken: [], reachesOut: false });
      if (size.width === 1400) expect(standing.lines).toBe(1);

      const selected = await command.evaluate((code) => {
        const selection = window.getSelection()!;
        selection.selectAllChildren(code);
        return selection.toString();
      });
      expect(selected).toBe(START_COMMAND);
      const sideways = await page.evaluate(
        () =>
          document.documentElement.scrollWidth -
          document.documentElement.clientWidth,
      );
      expect(sideways).toBe(0);
    });
  });

/** How the command stands in the note, which is given this width or keeps its own. */
const standingOf = (command: Locator, noteWidth?: number) =>
  command.evaluate((code, noteWidth) => {
    const note = code.closest<HTMLElement>("#note")!;
    if (noteWidth !== undefined) note.style.width = `${noteWidth}px`;
    const holder = code.parentElement!;
    const characters: [Node, number][] = [];
    const texts = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
    while (texts.nextNode())
      for (let at = 0; at < texts.currentNode.nodeValue!.length; at++)
        characters.push([texts.currentNode, at]);
    const words = [...code.textContent!.matchAll(/\S+/g)].map((word) => {
      const range = document.createRange();
      range.setStart(...characters[word.index]);
      const [node, at] = characters[word.index + word[0].length - 1];
      range.setEnd(node, at + 1);
      return { argument: word[0], range };
    });
    const linesOf = (ranges: Range[]) =>
      new Set(
        ranges.flatMap((range) =>
          [...range.getClientRects()].map(({ top }) => Math.round(top)),
        ),
      ).size;

    const room = holder.getBoundingClientRect().width;
    holder.style.whiteSpace = "nowrap";
    const boxes = words.map(({ range }) => range.getBoundingClientRect());
    holder.style.whiteSpace = "";
    /* Less than a pixel is left to rounding. */
    const fits = (width: number) => width <= room - 1;
    return {
      noteWidth: note.getBoundingClientRect().width,
      lines: linesOf(words.map(({ range }) => range)),
      commandFits: fits(boxes.at(-1)!.right - boxes[0].left),
      argumentsFit: boxes.every(({ width }) => fits(width)),
      broken: words
        .filter(
          ({ range }, at) => fits(boxes[at].width) && linesOf([range]) > 1,
        )
        .map(({ argument }) => argument),
      reachesOut:
        code.getBoundingClientRect().right >
          note.getBoundingClientRect().right ||
        note.scrollWidth > note.clientWidth,
    };
  }, noteWidth);

/** The command in the note of a desk whose host is away. */
async function openAwayNote(
  context: BrowserContext,
  host: StandInHost,
  sid: string,
) {
  await (await openFirst(context, `/#${sid}`)).page.close();
  host.stop();
  const { page } = await openAgain(context, `/#${sid}`);
  const command = page.locator("#note code");
  await expect(command).toHaveText(START_COMMAND);
  return { page, command };
}

test("the command that starts the server stands on one line where that has room, and breaks inside an argument only where that alone is wider than the line", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "the note is a desk's");
  const { sid } = await sessions.add();
  const { command } = await openAwayNote(context, host, sid);

  // The note is narrowed step by step, so that the end of a line passes through every place in the
  // command, whatever the font.
  const standings = [await standingOf(command)];
  for (let width = standings[0].noteWidth; width > 60; width -= 8)
    standings.push(await standingOf(command, width));

  const whole = standings.filter(({ commandFits }) => commandFits);
  const broken = standings.filter(({ commandFits }) => !commandFits);
  expect(new Set(whole.map(({ lines }) => lines))).toEqual(new Set([1]));
  expect(broken.some(({ argumentsFit }) => argumentsFit)).toBe(true);
  expect(broken.some(({ argumentsFit }) => !argumentsFit)).toBe(true);
  expect(standings.flatMap(({ broken }) => broken)).toEqual([]);
  expect(standings.filter(({ reachesOut }) => reachesOut)).toEqual([]);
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

const boxIn = (page: Page, place: "overview" | "control") =>
  page.locator(`.message-box[data-place="${place}"]`);

const picturesIn = (page: Page, place: "overview" | "control") =>
  boxIn(page, place).getByRole("button", { name: "Add images" });

/** Goes from Control to the box of the Overview, which a phone has behind its message button. */
async function leaveControlForBox(page: Page, isMobile: boolean) {
  await leaveControl(page, isMobile);
  if (isMobile) await openMessageBox(page);
}

/**
 * Stands in for the server's delivery of messages to a session, which delivers them all unless
 * `refusal` says why not. To be called before the page is opened.
 */
async function standInForDelivery(target: Page | BrowserContext, sid: string) {
  const delivery = { texts: [] as string[], refusal: "" };
  const listed: { id: string; state: "delivered" }[] = [];
  const replies = await BoardReplies.of(target);
  replies.change((reply) =>
    changeSession(reply, sid, {
      takesMessages: true,
      images: true,
      messages: listed,
    }),
  );
  await target.route("**/api/sessions/*/messages", async (route) => {
    const { text } = route.request().postDataJSON() as { text: string };
    const id = `m-${delivery.texts.push(text)}`;
    if (delivery.refusal)
      return route.fulfill({ status: 409, json: { error: delivery.refusal } });
    listed.push({ id, state: "delivered" });
    await route.fulfill({ json: { id } });
  });
  return delivery;
}

for (const place of ["overview", "control"] as const)
  test(`a message typed in the box of the ${place} stays there while the host is away, and is sent once when the user sends it`, async ({
    page,
    host,
    sessions,
    terminal,
    isMobile,
  }) => {
    const { sid } = await sessions.add();
    const delivery = await standInForDelivery(page, sid);
    await openControl(page, terminal, sid);
    if (place === "overview") await leaveControlForBox(page, isMobile);
    const sent = () => [
      ...delivery.texts,
      ...terminal.frames("message").map(({ text }) => text),
    ];
    const field = boxIn(page, place).locator(".message-text");
    const send = boxIn(page, place).locator(".message-send");
    await field.fill("Label shelf 3 first.");
    await expect(send).toBeEnabled();

    host.stop();
    await poll(page);
    await expectHeld(send);
    await field.press("Control+Enter");
    await send.click({ force: true });
    await expect(field).toHaveValue("Label shelf 3 first.");
    await expect(page.locator(".sent-message")).toHaveCount(0);

    host.start();
    await poll(page);
    await expect(send).toBeEnabled();
    await expect(field).toHaveValue("Label shelf 3 first.");
    expect(sent()).toEqual([]);

    await send.click();
    await expect(field).toHaveValue("");
    await poll(page);
    expect(sent()).toEqual(["Label shelf 3 first."]);
  });

test("a message that was not delivered stays as it is while the host is away, and can be sent again after that", async ({
  page,
  host,
  sessions,
  terminal,
  isMobile,
}) => {
  const { sid } = await sessions.add();
  const delivery = await standInForDelivery(page, sid);
  await openControl(page, terminal, sid);
  await leaveControlForBox(page, isMobile);
  const line = page.locator(".overview-foot .sent-message");
  const button = (name: string) =>
    line.getByRole("button", { name, exact: true });

  delivery.refusal = "The session is busy.";
  await boxIn(page, "overview")
    .locator(".message-text")
    .fill("Label shelf 3 first.");
  await boxIn(page, "overview").locator(".message-send").click();
  await expect(line).toContainText("Could not deliver. The session is busy.");
  const words = await line.innerText();

  host.stop();
  await poll(page);
  await expectHeld(button("Send again"));
  await expect(button("Copy")).toBeEnabled();
  await expect(button("Discard")).toBeEnabled();
  await button("Send again").click({ force: true });
  await expect(line).toHaveAttribute("data-state", "failed");
  expect(await line.innerText()).toBe(words);

  host.start();
  delivery.refusal = "";
  await poll(page);
  await expect(button("Send again")).toBeEnabled();
  expect(delivery.texts).toHaveLength(1);
  await button("Send again").click();
  await expect(line).toContainText("Delivered.");
  expect(delivery.texts).toEqual(Array(2).fill("Label shelf 3 first."));
});

test("a phone's message button opens the box while the host is away, which stays open with its text as the host returns and goes", async ({
  page,
  host,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "a desk has no message button");
  const { sid } = await sessions.add({ items: ITEMS });
  const delivery = await standInForDelivery(page, sid);
  await page.clock.install();
  await page.goto(`/#${sid}`);
  const field = boxIn(page, "overview").locator(".message-text");
  const send = boxIn(page, "overview").locator(".message-send");
  const expectKept = async () => {
    await expectBoxOpen(page);
    await expect(field).toHaveValue("Label shelf 3 first.");
    expect(delivery.texts).toEqual([]);
  };
  await expect(messageButton(page)).toBeEnabled();

  host.stop();
  await poll(page);
  await expect(awayLine(page, isMobile)).toContainText(awayWords(isMobile));
  await expect(messageButton(page)).toBeEnabled();
  await expect(messageButton(page)).toHaveAccessibleName(
    "Message to the session",
  );
  await openMessageBox(page);
  await expect(field).toBeFocused();
  await field.fill("Label shelf 3 first.");
  await expectHeld(send);
  await field.press("Control+Enter");
  await send.tap({ force: true });
  await expectKept();

  host.start();
  await poll(page);
  await expect(send).toBeEnabled();
  await expectKept();

  host.stop();
  await poll(page);
  await expectHeld(send);
  await expectKept();

  host.start();
  await poll(page);
  await expect(send).toBeEnabled();
  await expectKept();
  await send.tap();
  await expect(field).toHaveValue("");
  await poll(page);
  expect(delivery.texts).toEqual(["Label shelf 3 first."]);
});

test("a phone's page started from the device has the message button and its box, and the first read moves nothing in their row", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "a desk has no row of the places");
  const { sid } = await sessions.add({ items: ITEMS });
  const delivery = await standInForDelivery(context, sid);
  await (await openFirst(context, `/#${sid}`)).page.close();
  const release = host.hold(BOARD_READS);

  const { page } = await openAgain(context, `/#${sid}`);
  const field = boxIn(page, "overview").locator(".message-text");
  const send = boxIn(page, "overview").locator(".message-send");
  const places = page.locator("#places-bar .place-button");
  const row = async () => ({
    bar: await rectangleOf(page.locator("#places-bar")),
    places: await Promise.all((await places.all()).map(rectangleOf)),
    button: await rectangleOf(messageButton(page)),
  });
  await expect(rowOf(page, "loan-period")).toBeVisible();
  await expect(messageButton(page)).toBeEnabled();
  const before = await row();
  expect(before.places.length).toBeGreaterThan(1);

  await openMessageBox(page);
  const box = await rectangleOf(overviewFoot(page));
  await field.fill("Label shelf 3 first.");
  await expectHeld(send);
  await field.press("Control+Enter");

  host.stop();
  await expect(awayLine(page, isMobile)).toContainText(awayWords(isMobile));
  await expectHeld(send);
  await field.press("Control+Enter");
  await expectBoxOpen(page);
  await expect(field).toHaveValue("Label shelf 3 first.");

  release();
  host.start();
  await poll(page);
  await expectReached(page, isMobile);
  await expect(send).toBeEnabled();
  await expectBoxOpen(page);
  await expect(field).toHaveValue("Label shelf 3 first.");
  await expect(field).toBeFocused();
  expect(await rectangleOf(overviewFoot(page))).toEqual(box);
  await closeMessageBox(page);
  expect(await row()).toEqual(before);
  expect(delivery.texts).toEqual([]);

  await openMessageBox(page);
  await send.tap();
  await expect(field).toHaveValue("");
  await poll(page);
  expect(delivery.texts).toEqual(["Label shelf 3 first."]);
});

test("a desk's page started from the device has the message box at its foot, and the first read moves neither it nor the lists", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone's box opens from its message button");
  const { sid } = await sessions.add({ items: ITEMS });
  const delivery = await standInForDelivery(context, sid);
  const first = await openFirst(context, `/#${sid}`);
  await leaveControl(first.page, isMobile);
  await expect(boxIn(first.page, "overview")).toBeVisible();
  await first.page.close();
  const release = host.hold(BOARD_READS);

  const { page } = await openAgain(context, `/#${sid}`);
  const field = boxIn(page, "overview").locator(".message-text");
  const send = boxIn(page, "overview").locator(".message-send");
  const standing = async () => ({
    lists: await rectangleOf(page.locator("#main-scroll")),
    item: await rectangleOf(rowOf(page, "loan-period")),
    foot: await rectangleOf(overviewFoot(page)),
    field: await rectangleOf(field),
    send: await rectangleOf(send),
  });
  await expect(page.locator(".state-age")).toBeVisible();
  await expect(field).toBeVisible();
  await expectHeld(send);
  const before = await standing();

  await field.fill("Label shelf 3 first.");
  await field.press("Control+Enter");
  await send.click({ force: true });
  await expect(field).toHaveValue("Label shelf 3 first.");
  await expect(page.locator(".sent-message")).toHaveCount(0);
  await field.focus();

  release();
  await expect(page.locator(".state-age")).toHaveCount(0);
  await expect(send).toBeEnabled();
  await expect(field).toHaveValue("Label shelf 3 first.");
  await expect(field).toBeFocused();
  expect(await standing()).toEqual(before);
  expect(delivery.texts).toEqual([]);

  await send.click();
  await expect(field).toHaveValue("");
  await poll(page);
  expect(delivery.texts).toEqual(["Label shelf 3 first."]);
});

/** The colours of a control, of which a key draws its ground and edge on its face. */
const coloursOf = (control: Locator) =>
  control.evaluate((button) => {
    for (const transition of button.getAnimations()) transition.finish();
    const face = getComputedStyle(button.querySelector(".key-face") ?? button);
    return {
      ink: getComputedStyle(button).color,
      ground: face.backgroundColor,
      edge: face.borderTopColor,
    };
  });

async function coloursWhilePressed(page: Page, control: Locator) {
  const { left, top, width, height } = await rectangleOf(control);
  await page.mouse.move(left + width / 2, top + height / 2);
  await page.mouse.down();
  const pressed = await coloursOf(control);
  await page.mouse.up();
  return pressed;
}

for (const { where, keyboardOpen, forcedColors } of [
  { where: "", keyboardOpen: false, forcedColors: "none" },
  {
    where: " while the on-screen keyboard is open",
    keyboardOpen: true,
    forcedColors: "none",
  },
  {
    where: " with forced colours",
    keyboardOpen: false,
    forcedColors: "active",
  },
] as const)
  test(`a held key and picture button look like disabled ones, also under a press${where}`, async ({
    page,
    host,
    sessions,
    terminal,
    isMobile,
  }) => {
    test.skip(!isMobile, "a desk has no row of keys");
    await page.emulateMedia({ forcedColors });
    const keyboard = await PhoneKeyboard.of(page);
    const { sid } = await sessions.add();
    await standInForDelivery(page, sid);
    await openControl(page, terminal, sid);
    await boxIn(page, "control").locator(".message-text").tap();
    if (keyboardOpen) {
      await keyboard.leaves({ height: 440, top: 0 });
      await expect(page.locator(".wrap")).toHaveAttribute(
        "data-keyboard",
        "session",
      );
    }
    const key = (name: string) =>
      page.locator("#key-row").getByRole("button", { name, exact: true });
    const controls = {
      "the Enter key": key("Enter"),
      "the Up arrow key": key("Up arrow"),
      // With forced colours the browser draws the border of this button, by the attribute it knows.
      ...(forcedColors === "none" && {
        "the picture button": picturesIn(page, "control"),
      }),
    };

    host.stop();
    await poll(page);
    const held: Record<string, Awaited<ReturnType<typeof coloursOf>>> = {};
    for (const [name, control] of Object.entries(controls)) {
      await expectHeld(control);
      held[name] = await coloursOf(control);
      expect
        .soft(await coloursWhilePressed(page, control), `${name} under a press`)
        .toEqual(held[name]);
    }

    await terminal.close();
    for (const [name, control] of Object.entries(controls)) {
      await runUntil(page, `${name} is disabled`, () =>
        control.evaluate((button: HTMLButtonElement) => button.disabled),
      );
      const disabled = await coloursOf(control);
      // Forced colours draw the text of every button that is not disabled alike.
      if (forcedColors === "active")
        expect.soft(held[name].edge, name).toBe(disabled.edge);
      else expect.soft(held[name], name).toEqual(disabled);
    }
  });

test("the Overview's picture button opens Control while the host is away, where the button for pictures is held", async ({
  page,
  host,
  sessions,
  terminal,
  isMobile,
}) => {
  const { sid } = await sessions.add();
  await standInForDelivery(page, sid);
  await openControl(page, terminal, sid);
  await expect(picturesIn(page, "control")).toBeEnabled();
  await leaveControlForBox(page, isMobile);

  host.stop();
  await poll(page);
  await expectHeld(boxIn(page, "overview").locator(".message-send"));
  await expect(picturesIn(page, "overview")).toBeEnabled();
  await expect(picturesIn(page, "overview")).toHaveAccessibleDescription(
    "Add images",
  );
  await picturesIn(page, "overview").click();

  await expect(boxIn(page, "control")).toBeVisible();
  await expectHeld(picturesIn(page, "control"));
});
