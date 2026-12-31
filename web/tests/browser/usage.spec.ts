/* The usage strip, the usage line, the figures of the sessions and the view of all usage, with both
   routes answered by the case. */

import type { Locator, Page, Route } from "@playwright/test";

import type {
  MachineReply,
  UsageAccount,
  UsageReply,
} from "../../src/payloads";
import { BoardReplies, changeSession } from "./board-replies";
import { openControl, resizeWindowTo, runUntil } from "./control-view";
import { deployEntry, deployOffer, DeployQueue } from "./deploy-queue";
import { openFirst } from "./kept-page";
import { backButton, backToList } from "./navigation";
import { poll, rowOf, scrollRowTo, shelves } from "./overview";
import { PhoneKeyboard } from "./phone-keyboard";
import { giveTag } from "./tagged-sessions";
import { rectangleOf, scrollOf } from "./support/geometry";
import {
  account,
  accounts,
  GIB,
  machineReply,
  measured,
  MEASURING_MACHINE,
  MISSING,
  NOW,
  Resources,
  UNMETERED_MACHINE,
  usageReply,
  windowOf,
} from "./support/resources";
import {
  expect,
  test,
  testOnStandInHost as hostTest,
  type TestSessions,
} from "./support/test";
import { useWideFont } from "./support/wide-font";

const WIDE = { width: 1920, height: 1080 };
const DESK = { width: 1400, height: 900 };
const THREE_PLACES = { width: 1300, height: 800 };
const TABLET = { width: 1133, height: 744 };
const NARROWEST = { width: 900, height: 744 };
const PHONE = { width: 390, height: 844 };
const SMALL_PHONE = { width: 375, height: 667 };
const NARROW_PHONE = { width: 360, height: 640 };
const NARROWER_THAN_ANY = { width: 240, height: 640 };
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const SETTLED_MS = 1000;
/* The most room after which the strip still draws the line after its last account. */
const CLOSE_BEHIND = 81;

const plainSpaces = (text: string) => text.replace(/\s/g, " ");

const rowOfSession = (page: Page, sid: string) =>
  page.locator(`[id="tab-${sid}"]`);

async function open(
  page: Page,
  path: string,
  answers: Parameters<typeof Resources.answer>[1] = {},
): Promise<Resources> {
  await page.clock.install({ time: NOW });
  const resources = await Resources.answer(page, answers);
  await page.goto(path);
  return resources;
}

/* Sets the window's size and lets the page lay itself out for it. */
async function resizeTo(page: Page, size: { width: number; height: number }) {
  await resizeWindowTo(page, size);
  await page.evaluate(
    () =>
      new Promise<void>((resolve) =>
        requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
      ),
  );
}

/* What is wrong with how a part's figures stand in it: cut, over one another, or out of it. */
function crowding(part: Locator): Promise<string[]> {
  return part.evaluate((element) => {
    const wrong: string[] = [];
    const outer = element.getBoundingClientRect();
    const seen = (child: Element) => {
      const box = child.getBoundingClientRect();
      return box.width > 1 && box.height > 1;
    };
    const whole = element.querySelectorAll(
      ".usage-percent, .usage-figure, .usage-left, .usage-age, .usage-label, .usage-meter, .usage-more, .usage-rest",
    );
    for (const figure of whole) {
      if (!seen(figure)) continue;
      const box = figure.getBoundingClientRect();
      if (figure.scrollWidth > figure.clientWidth + 0.5)
        wrong.push(`cut: ${figure.textContent}`);
      if (box.left < outer.left - 0.5 || box.right > outer.right + 0.5)
        wrong.push(`outside: ${figure.textContent}`);
      let holder = figure.parentElement!;
      while (holder !== element) {
        const held = holder.getBoundingClientRect();
        if (box.right > held.right + 0.5)
          wrong.push(`out of its box: ${figure.textContent}`);
        holder = holder.parentElement!;
      }
    }
    for (const row of [
      element,
      ...element.querySelectorAll(".usage-row, .usage-values"),
    ]) {
      const parts = [...row.children].filter(
        (child) => !child.matches(".visually-hidden") && seen(child),
      );
      for (const [index, child] of parts.entries()) {
        const before = parts[index - 1];
        if (
          before &&
          !child.matches(".usage-rows, .icon") &&
          child.getBoundingClientRect().left <
            before.getBoundingClientRect().right - 0.5
        )
          wrong.push(
            `over one another: ${before.textContent} and ${child.textContent}`,
          );
      }
    }
    return wrong;
  });
}

/* Which names are cut and which bars are narrower than `fullBar` in a row that has room left: at its
   end, before what is pushed to its end, or behind the dot of an active account. */
function shrunkBesideRoom(part: Locator, fullBar = 0): Promise<string[]> {
  return part.evaluate((element, fullBar) => {
    /* A part of a pixel is enough for an ellipsis, and the whole numbers of a scroll hide it. */
    const isCut = (name: Element) => {
      const words = document.createRange();
      words.selectNodeContents(name);
      return (
        words.getBoundingClientRect().width >
        name.getBoundingClientRect().width + 0.02
      );
    };
    const rows = [...element.querySelectorAll(".usage-row")];
    return (rows.length ? rows : [element]).flatMap((row) => {
      const blank = [...row.querySelectorAll(".usage-active")].map(
        (active) =>
          active.getBoundingClientRect().right -
          active.querySelector(".usage-dot")!.getBoundingClientRect().right,
      );
      const pushed = row.querySelector(".usage-rest, .usage-meter");
      if (pushed) {
        blank.push(parseFloat(getComputedStyle(pushed).marginLeft));
        /* On the strip the line after the last account takes the room before the meters. */
        for (const rule of row.querySelectorAll(":scope > .usage-rule")) {
          const { flexGrow, marginLeft } = getComputedStyle(rule);
          if (Number(flexGrow) > 0)
            blank.push(
              rule.getBoundingClientRect().width - 1 - parseFloat(marginLeft),
            );
        }
      } else {
        const tail = row.querySelector(".usage-values") ?? row;
        blank.push(
          tail.getBoundingClientRect().right -
            tail.lastElementChild!.getBoundingClientRect().right,
        );
      }
      if (Math.max(...blank) < 1) return [];
      return [
        ...[...row.querySelectorAll(".usage-name")]
          .filter(isCut)
          .map((name) => `cut: ${name.textContent}`),
        ...[...row.querySelectorAll(".usage-bar")]
          .map((bar) => bar.getBoundingClientRect().width)
          .filter((width) => width < fullBar - 0.5)
          .map((width) => `a bar of ${width} px`),
      ];
    });
  }, fullBar);
}

/* Which names of accounts are cut though a bar beside them is wider than `leastBar`, and which bars
   are narrower than that. */
function cutBesideBars(part: Locator, leastBar: number): Promise<string[]> {
  return part.evaluate((element, leastBar) => {
    const bars = [...element.querySelectorAll(".usage-bar")].map(
      (bar) => bar.getBoundingClientRect().width,
    );
    const names = element.querySelectorAll(".usage-name:not(.usage-host)");
    const cut = [...names].filter((name) => {
      const words = document.createRange();
      words.selectNodeContents(name);
      return (
        words.getBoundingClientRect().width >
        name.getBoundingClientRect().width + 0.02
      );
    });
    return [
      ...(bars.some((width) => width > leastBar + 0.5)
        ? cut.map((name) => `cut: ${name.textContent}`)
        : []),
      ...bars
        .filter((width) => width < leastBar - 0.5)
        .map((width) => `a bar of ${width} px`),
    ];
  }, leastBar);
}

/* How the name of the account on the usage line stands against the cap of the labels' column, a
   third of the rows' width, and what has given way beside it. */
function labelColumn(part: Locator) {
  return part.locator(".usage-rows").evaluate((rows) => {
    const row = rows.querySelector(".usage-row")!;
    const name = row.querySelector(".usage-name")!;
    const words = document.createRange();
    words.selectNodeContents(name);
    const wordsWidth = words.getBoundingClientRect().width;
    const width = name.getBoundingClientRect().width;
    const rest = row.querySelector(".usage-rest")!;
    /* "more" is out of sight where it does not stand within the box of the count. */
    const texts = document.createTreeWalker(rest, NodeFilter.SHOW_TEXT);
    let isRestShort = false;
    while (texts.nextNode()) {
      const start = texts.currentNode.textContent!.indexOf("more");
      if (start < 0) continue;
      const word = document.createRange();
      word.setStart(texts.currentNode, start);
      word.setEnd(texts.currentNode, start + "more".length);
      const seen = word.getBoundingClientRect();
      const box = rest.getBoundingClientRect();
      isRestShort =
        seen.top >= box.bottom - 0.5 || seen.right > box.right + 0.5;
    }
    return {
      cap: rows.getBoundingClientRect().width / 3,
      wordsWidth,
      width,
      isCut: wordsWidth > width + 0.02,
      bars: [...row.querySelectorAll(".usage-bar")].map(
        (bar) => bar.getBoundingClientRect().width,
      ),
      isRestShort,
      /* Where what follows each label begins. */
      starts: [...rows.querySelectorAll(".usage-row")].map(
        (each) =>
          each
            .querySelector(".usage-name")!
            .nextElementSibling!.getBoundingClientRect().left,
      ),
    };
  });
}

/* What is wrong with where the labels of the plots' scales stand: over a curve, cut, away from
   their lines, or with the times under them. */
function scaleFaults(details: Locator): Promise<string[]> {
  return details.evaluate((element) =>
    [...element.querySelectorAll(".usage-plot")].flatMap((plot) => {
      const outer = plot.getBoundingClientRect();
      const area = plot
        .querySelector(".usage-plot-box")!
        .getBoundingClientRect();
      const wrong = [...plot.querySelectorAll(".usage-scale")].flatMap(
        (label, index) => {
          const box = label.getBoundingClientRect();
          const words = label.textContent;
          const faults: string[] = [];
          if (
            box.right > area.left + 0.5 &&
            box.left < area.right - 0.5 &&
            box.bottom > area.top + 0.5 &&
            box.top < area.bottom - 0.5
          )
            faults.push(`over the curve: ${words}`);
          if (
            box.left < outer.left - 0.5 ||
            label.scrollWidth > label.clientWidth + 0.5 ||
            box.height > 17
          )
            faults.push(`not whole: ${words}`);
          /* The first hangs from the upper line, the second is centred on the line of the half. */
          const away =
            index === 0
              ? box.top - area.top
              : (box.top + box.bottom) / 2 - (area.top + area.bottom) / 2;
          if (Math.abs(away) > 1.5) faults.push(`off its line: ${words}`);
          return faults;
        },
      );
      const times = plot
        .querySelector(".usage-plot-times")!
        .getBoundingClientRect();
      if (Math.abs(times.left - area.left) > 0.5)
        wrong.push("the times do not stand under the plot");
      return wrong;
    }),
  );
}

/* Which times in the lines of a row are broken, or are not on one line with the word before them
   though the row's line has the width for both. */
function brokenTimes(row: Locator): Promise<string[]> {
  return row.evaluate((element) =>
    [...element.querySelectorAll(".grouped-line .line-part")].flatMap(
      (part) => {
        const broken = (words: RegExp) => {
          const said = words.exec(part.textContent);
          if (!said) return [];
          const range = document.createRange();
          const texts = document.createTreeWalker(part, NodeFilter.SHOW_TEXT);
          let before = 0;
          while (texts.nextNode()) {
            const text = texts.currentNode as Text;
            const start = said.index - before;
            if (start >= 0 && start < text.length) range.setStart(text, start);
            range.setEnd(text, text.length);
            before += text.length;
          }
          const boxes = [...range.getClientRects()];
          const lines = new Set(boxes.map(({ top }) => Math.round(top)));
          if (lines.size === 1) return [];
          const width = boxes.reduce((sum, box) => sum + box.width, 0);
          return [{ words: said[0], width }];
        };
        /* The words of a time hold together by spaces that do not break. */
        const time = broken(/[^ ]+\u00a0[^ ]+$/);
        const room = part.closest(".grouped-line")!.clientWidth;
        const withWord = broken(/[^ ]+ [^ ]+\u00a0[^ ]+$/).filter(
          ({ width }) => width <= room,
        );
        return [...time, ...withWord].map(({ words }) => words);
      },
    ),
  );
}

/* Which of the account names stand, and the words of "+N". */
async function named(part: Locator): Promise<string[]> {
  return part.locator(".usage-name, .usage-more").allTextContents();
}

/* The account in use is the one furthest from a limit, and the last as the server has them. */
function lastInUse(count: number): UsageAccount[] {
  return accounts(count).map((one, index) =>
    index < count - 1 ? one : { ...one, active: true, roseSecondsAgo: 30 },
  );
}

/* The largest gap within an account on the strip, and the room before and after each line that
   parts the strip's groups. */
function partings(strip: Locator) {
  return strip.evaluate((element) => {
    const box = (part: Element) => part.getBoundingClientRect();
    const isSeen = (part: Element) =>
      !part.matches(".visually-hidden") &&
      part.checkVisibility({ visibilityProperty: true }) &&
      box(part).width > 0;
    const isLine = (part: Element) => part.matches(".usage-rule");
    /* A line out of sight still ends its account. */
    const parts = [...element.children].filter(
      (part) => isSeen(part) || isLine(part),
    );
    const between = (left: Element, right: Element) =>
      box(right).left - box(left).right;
    const inner: number[] = [];
    let isAccount = false;
    for (const [index, part] of parts.entries()) {
      if (part.matches(".usage-name")) isAccount = true;
      if (isLine(part)) isAccount = false;
      if (!isAccount) continue;
      const before = parts[index - 1];
      if (before && !isLine(before) && !part.matches(".usage-name"))
        inner.push(between(before, part));
      if (!part.matches(".usage-windows")) continue;
      const cells = [...part.children].filter(isSeen);
      for (const cell of cells) {
        const rowMates = cells.filter(
          (other) =>
            box(other).left > box(cell).left &&
            box(other).top < box(cell).bottom &&
            box(other).bottom > box(cell).top,
        );
        if (rowMates.length)
          inner.push(
            Math.min(...rowMates.map((other) => between(cell, other))),
          );
      }
    }
    /* The line stands at the start of its part, which after the last account reaches up to what
       follows. */
    const isDrawn = (part: Element) =>
      isSeen(part) && getComputedStyle(part, "::before").content !== "none";
    return {
      inner: Math.max(...inner),
      /* From the start of the line after the last account to what follows it. */
      roomAtEnd: parts.flatMap((part, index) =>
        isLine(part) &&
        isSeen(part) &&
        !parts[index + 1]!.matches(".usage-name, .usage-more")
          ? [box(parts[index + 1]!).left - box(part).left]
          : [],
      )[0],
      lines: parts.flatMap((part, index) => {
        if (!isLine(part) || !isDrawn(part)) return [];
        const { left } = box(part);
        const drawn = getComputedStyle(part, "::before");
        const next = parts[index + 1]!;
        return [
          {
            before: left - box(parts[index - 1]!).right,
            after: box(next).left - (left + parseFloat(drawn.width)),
            height: parseFloat(drawn.height),
          },
        ];
      }),
    };
  });
}

/* `between` lines stand before an account or "+N"; one more ends the last of them where the machine's
   figures follow close behind it. */
async function expectParted(strip: Locator, between: number, where: string) {
  const parted = await partings(strip);
  const endsClose =
    parted.roomAtEnd !== undefined && parted.roomAtEnd <= CLOSE_BEHIND;
  expect(parted.lines, where).toHaveLength(between + (endsClose ? 1 : 0));
  for (const { before, after, height } of parted.lines) {
    expect.soft(before, where).toBeGreaterThanOrEqual(2 * parted.inner);
    expect.soft(after, where).toBeGreaterThanOrEqual(2 * parted.inner);
    expect.soft(height, where).toBe(32);
  }
}

async function cutSides(page: Page, inset: number) {
  return page.addStyleTag({
    content: `:root{--inset-left:${inset}px;--inset-right:${inset}px}`,
  });
}

test.describe("the usage strip", () => {
  test.skip(({ isMobile }) => isMobile, "a phone has the usage line");

  test("is 56 px high with every figure whole, however many accounts and however wide", async ({
    page,
  }) => {
    const active = { active: true, roseSecondsAgo: 30 };
    /* The longer names among the first, which are the ones shown. */
    const names = ["north", "pier-two", "harbour", "south"];
    const listed = (count: number) =>
      accounts(count).map((one, index) => ({
        ...one,
        label: names[index] ?? one.label,
        ...(index < 3 ? active : {}),
      }));
    /* The widest figures a machine of this size is likely to have. */
    const busy = machineReply({
      history: [100, 100],
      usedGib: 58.9,
      totalGib: 62.7,
    });
    const resources = await open(page, "/", {
      usage: usageReply(listed(1)),
      machine: busy,
    });
    const strip = page.locator("#usage-strip");
    await expect(strip).toContainText("north");

    const holds = async (where: string) => {
      await expect(strip, where).toBeVisible();
      expect((await rectangleOf(strip)).height, where).toBe(56);
      expect(await crowding(strip), where).toEqual([]);
      for (const whole of [strip, page.locator("html")]) {
        const { width, visibleWidth } = await scrollOf(whole);
        expect(width, where).toBeLessThanOrEqual(visibleWidth);
      }
    };

    /* A screen whose sides are cut into, as a phone on its side has it. The wide font leaves too
       little for three panes there, so only the usual one is held to it. */
    resources.usage = usageReply(listed(8));
    await page.clock.runFor(MINUTE);
    await expect(strip).toContainText("5 more");
    for (const { width, inset } of [
      { width: 900, inset: 40 },
      { width: 932, inset: 59 },
    ]) {
      /* The page reads what is cut away when the window changes its size. */
      const style = await cutSides(page, inset);
      await page.setViewportSize({ width, height: NARROWEST.height });
      await expect
        .poll(async () => (await rectangleOf(strip)).width)
        .toBe(width - 2 * inset);
      await holds(`${width} px cut into by ${inset} px at each side`);
      await style.evaluate((element) => (element as Element).remove());
      await resizeTo(page, DESK);
    }

    for (const font of ["the usual font", "the wide font"]) {
      if (font === "the wide font") await useWideFont(page);
      for (const count of [1, 2, 5, 8]) {
        resources.usage = usageReply(listed(count));
        await page.clock.runFor(MINUTE);
        await expect(strip).toContainText(
          count > 3 ? `${count - 3} more` : listed(count).at(-1)!.label,
        );
        for (const size of [DESK, THREE_PLACES, TABLET, NARROWEST]) {
          await resizeTo(page, size);
          const where = `${count} accounts at ${size.width} px in ${font}`;
          const places = size.width >= THREE_PLACES.width ? 3 : 2;
          const shown = listed(count)
            .slice(0, places)
            .map(({ label }) => label);
          if (count > places) shown.push(`+${count - places}`);
          await expect.poll(() => named(strip), where).toEqual(shown);
          await holds(where);
          expect.soft(await shrunkBesideRoom(strip), where).toEqual([]);
          /* The small lines and the bars stand wherever no side of the screen is cut into. */
          await expect(
            strip.locator(".usage-graph").first(),
            where,
          ).toBeVisible();
          expect(
            (await rectangleOf(strip.locator(".usage-bar").first())).width,
            where,
          ).toBeGreaterThanOrEqual(12);
        }
        await resizeTo(page, DESK);
      }
    }
  });

  test("parts each account from what follows it by a line with twice the room of any gap within one", async ({
    page,
  }) => {
    const active = { active: true, roseSecondsAgo: 30 };
    const two = [account("north", active), account("south")];
    const three = [
      account("breakwater-and-harbour", active),
      account("lighthouse-keepers", { status: "sign_in_needed" }),
      account("north-boathouse", active),
    ];
    const resources = await open(page, "/", { usage: usageReply(two) });
    const strip = page.locator("#usage-strip");
    await expect(strip).toContainText("42%");

    for (const font of ["the usual font", "the wide font"]) {
      if (font === "the wide font") await useWideFont(page);
      for (const listed of [two, three]) {
        resources.usage = usageReply(listed);
        await page.clock.runFor(MINUTE);
        await expect(strip).toContainText(listed[1]!.label);
        for (const size of [NARROWEST, TABLET, DESK, WIDE]) {
          await resizeTo(page, size);
          const where = `${listed.length} accounts at ${size.width} px in ${font}`;
          /* The minutes run through at once may have left the host looking away for a moment. */
          await expect(strip.locator(".usage-figure").first()).toBeVisible();
          /* One before each further account that stands, and one before "+1". */
          await expectParted(strip, listed.length - 1, where);
          const ending = strip.locator(".usage-rule").last();
          const drawn = () =>
            ending.evaluate(
              (rule) => getComputedStyle(rule, "::before").content !== "none",
            );
          if (size === WIDE) expect(await drawn(), where).toBe(false);
          if (size === NARROWEST) expect(await drawn(), where).toBe(true);
          if (size === DESK && listed === three)
            expect(await drawn(), where).toBe(true);
          expect(await crowding(strip), where).toEqual([]);
          expect((await rectangleOf(strip)).height, where).toBe(56);
        }
        await resizeTo(page, DESK);
      }
    }

    resources.machine = UNMETERED_MACHINE;
    await page.reload();
    await expect(strip).toContainText("north-boathouse");
    await expect(strip).not.toContainText("CPU");
    await expect(strip.locator(".usage-rule").last()).toBeHidden();
  });

  test("cuts no name of an account while a bar beside it is wider than its least", async ({
    page,
  }) => {
    const listed = lastInUse(4).map((one) =>
      one.active ? { ...one, label: "pier-two-long" } : one,
    );
    await open(page, "/", { usage: usageReply(listed) });
    const strip = page.locator("#usage-strip");
    await expect(strip).toContainText("pier-two-long");

    for (const size of [DESK, THREE_PLACES, TABLET, NARROWEST]) {
      await resizeTo(page, size);
      const where = `${size.width} px`;
      expect((await rectangleOf(strip)).height, where).toBe(56);
      expect(await crowding(strip), where).toEqual([]);
      expect.soft(await cutBesideBars(strip, 12), where).toEqual([]);
    }
  });

  test("ends the ground behind a short name as far from its words on the right as on the left", async ({
    page,
  }) => {
    const usedUpTo = (label: string, percent: number) =>
      account(label, { fiveHour: windowOf(percent, 3 * HOUR) });
    await open(page, "/", {
      usage: usageReply([usedUpTo("qa", 85), usedUpTo("north", 100)], {
        warnAtPercent: 80,
      }),
    });
    const strip = page.locator("#usage-strip");
    await expect(strip).toContainText("100%");

    expect(await tinted(strip)).toEqual(
      expect.arrayContaining(["qa orange", "north red"]),
    );
    expect(await unevenGrounds(strip)).toEqual([]);
  });
});

hostTest(
  "keeps the accounts parted, and each age within its own, while the host is away",
  async ({ context, host, isMobile }) => {
    hostTest.skip(isMobile, "a phone has the usage line");
    /* Times left so short that an age is wider than they are. */
    const soon = (minutes: number) => ({
      percent: 38,
      resetsAt: new Date(Date.now() + minutes * MINUTE).toISOString(),
    });
    const listed = ["north", "south"].map((label) =>
      account(label, { fiveHour: soon(20), sevenDay: soon(30) }),
    );
    await Resources.answerWithHost(context, {
      usage: usageReply(listed),
      machine: machineReply(),
    });
    const { page } = await openFirst(context);
    const strip = page.locator("#usage-strip");
    await expect(strip).toContainText("38%");
    await page.clock.pauseAt(Date.now() + MINUTE);
    host.stop();
    await poll(page);
    const ages = strip.locator(".usage-age");
    await expect(ages.first()).toBeVisible();
    await page.clock.fastForward("11:00");
    await page.clock.runFor(30_000);
    await expect(ages.first()).toHaveText(/\d+\smin\sago/);

    for (const size of [NARROWEST, TABLET, DESK, WIDE]) {
      /* The page's clock stands, so no frame is awaited. */
      await page.setViewportSize(size);
      const where = `${size.width} px`;
      /* The machine's figures are let go with the host: nothing follows the last account. */
      await expectParted(strip, listed.length - 1, where);
      await expect(strip.locator(".usage-rule").last()).toBeHidden();
      for (const age of await ages.all()) {
        const outside = await age.evaluate((element) => {
          const range = document.createRange();
          range.selectNodeContents(element);
          const words = range.getBoundingClientRect();
          const room = element.parentElement!.getBoundingClientRect();
          return words.right - room.right;
        });
        expect(outside, where).toBeLessThanOrEqual(0.5);
      }
    }
  },
);

/* Which words of a part have a ground of one of the two tints behind them. */
function tinted(part: Locator): Promise<string[]> {
  return part
    .locator(
      ".usage-name, .usage-name > span, .usage-percent > span, h4, .usage-rest, .usage-more",
    )
    .evaluateAll((elements) => {
      const colourOf = (token: string) => {
        const probe = document.createElement("span");
        probe.style.background = `var(${token})`;
        document.body.append(probe);
        const colour = getComputedStyle(probe).backgroundColor;
        probe.remove();
        return colour;
      };
      const tints = new Map([
        [colourOf("--usage-warn-tint"), "orange"],
        [colourOf("--tint-bad"), "red"],
      ]);
      return elements.flatMap((element) => {
        const tint = tints.get(getComputedStyle(element).backgroundColor);
        return tint ? [`${element.textContent} ${tint}`] : [];
      });
    });
}

/* The tinted names and percentages whose ground is not as wide as their words, and so has unequal
   sides, whichever element of a name carries the mark. */
function unevenGrounds(part: Locator): Promise<string[]> {
  return part
    .locator(
      ".usage-percent > [data-level], .usage-name[data-level], .usage-name > [data-level]",
    )
    .evaluateAll((marks) =>
      marks.flatMap((mark) => {
        const range = document.createRange();
        range.selectNodeContents(mark);
        const words = range.getBoundingClientRect();
        const ground = mark.getBoundingClientRect();
        const left = words.left - ground.left;
        const right = ground.right - words.right;
        return Math.abs(left - right) > 0.5
          ? [`${mark.textContent}: ${left} and ${right}`]
          : [];
      }),
    );
}

/* Where each thing that shows usage stands, and how large it is. */
function boxes(part: Locator): Promise<string[]> {
  return part.evaluate((element) =>
    [
      element,
      ...element.querySelectorAll(
        ".usage-row, .usage-account, h4, .usage-activity, .usage-name, .usage-window, .usage-limit, .usage-label, .usage-bar, .usage-percent, .usage-left, .usage-more, .usage-rule, .usage-figure",
      ),
    ].map((each) => {
      const { x, y, width, height } = each.getBoundingClientRect();
      return `${each.className || each.tagName}: ${x} ${y} ${width} ${height}`;
    }),
  );
}

/* The same boxes with the marks of the tint taken off and put back at once. */
async function unmarkedBoxes(part: Locator): Promise<string[]> {
  const marks = await part.evaluateHandle((element) =>
    [...element.querySelectorAll("[data-level]")].map((each) => {
      const level = each.getAttribute("data-level") ?? "";
      each.removeAttribute("data-level");
      return { each, level };
    }),
  );
  const unmarked = await boxes(part);
  await marks.evaluate((taken) => {
    for (const { each, level } of taken) each.setAttribute("data-level", level);
  });
  return unmarked;
}

test("tints what is running out on the strip, the line and the view, says it, and moves nothing", async ({
  page,
  isMobile,
}) => {
  /* Times left that stand for the minutes that the case lets pass. */
  const left = 71 * HOUR + 30 * MINUTE;
  const used = (label: string, five: number, week: number) =>
    account(label, {
      fiveHour: windowOf(five, left),
      sevenDay: windowOf(week, left),
    });
  const plain = { warnAtPercent: 100 };
  const warned = { warnAtPercent: 80 };
  const resources = await open(page, "/", {
    usage: usageReply([used("north", 99, 85)], plain),
  });
  const part = page.locator(isMobile ? "#usage-line" : "#usage-strip");
  const details = page.locator("#usage-details");
  const answer = async (listed: UsageAccount[], fields: typeof plain) => {
    resources.usage = usageReply(listed, fields);
    await page.clock.runFor(MINUTE);
  };

  await expect(part).toContainText("99%");
  expect(await tinted(part)).toEqual([]);
  await expect(part).not.toContainText("used up");
  const before = await boxes(part);

  await answer([used("north", 99, 85)], warned);
  await expect
    .poll(() => tinted(part))
    .toEqual(["north orange", "99% orange", "85% orange"]);
  expect(await boxes(part)).toEqual(before);

  await answer([used("north", 100, 85)], warned);
  await expect(part).toContainText("100%");
  expect(await tinted(part)).toEqual(["north red", "100% red", "85% orange"]);
  await expect(part).toContainText(
    /north: 5 hours 100%, used up, .*week 85%, nearly used up, /,
  );
  /* Where "100%" fits the 32 px that the line has for a percentage, nothing moves as it comes. A
     wider font makes its column wider, as any font does in the strip, whose columns are as wide as
     their figures. */
  const fitsTheLine = await part
    .locator(".usage-percent > span")
    .first()
    .evaluate((figure) => figure.getBoundingClientRect().width <= 32);
  expect(await boxes(part)).toEqual(
    isMobile && fitsTheLine ? before : await unmarkedBoxes(part),
  );
  expect(await unevenGrounds(part)).toEqual([]);

  await answer([used("north", 100, 40), used("south", 82, 30)], warned);
  await expect(part).toContainText("40%");
  /* The line of a phone has one account only, and marks its count of the others. */
  expect(await tinted(part)).toEqual([
    "north red",
    "100% red",
    ...(isMobile ? ["+1 more orange"] : ["south orange", "82% orange"]),
  ]);
  expect(await boxes(part)).toEqual(await unmarkedBoxes(part));
  if (isMobile)
    await expect(part).toContainText("1 more account, nearly used up.");

  if (isMobile) {
    /* The count is marked by the worst of those left out. */
    const third = used("harbour", 85, 10);
    await answer(
      [used("north", 100, 40), used("south", 30, 100), third],
      warned,
    );
    await expect(part).toContainText("2 more accounts, at least one used up.");
    expect(await tinted(part)).toContain("+2 more red");
    expect(await boxes(part)).toEqual(await unmarkedBoxes(part));
    await answer([used("north", 100, 40), used("south", 82, 30)], warned);
    await expect(part).toContainText("1 more account, nearly used up.");
  }

  await part.click();
  await expect(details.locator("h4").first()).toHaveText("north");
  expect(await tinted(details)).toEqual([
    "north red",
    "100% red",
    "south orange",
    "82% orange",
  ]);
  await expect(details.locator(".usage-limit .visually-hidden")).toHaveText([
    "used up",
    "nearly used up",
  ]);
  const south = details.locator(".usage-account").nth(1);
  const shownTinted = await boxes(south);
  expect(shownTinted).toEqual(await unmarkedBoxes(south));
  await answer([used("north", 100, 40), used("south", 82, 30)], plain);
  await expect(details.locator(".usage-limit .visually-hidden")).toHaveText([
    "used up",
  ]);
  expect(await tinted(details)).toEqual(["north red", "100% red"]);
  expect(await boxes(south)).toEqual(shownTinted);
});

test("puts the account in use first on the strip and in the view of all usage", async ({
  page,
  isMobile,
}) => {
  test.skip(isMobile, "a phone has the usage line");
  await open(page, "/", { usage: usageReply(lastInUse(4)) });
  const strip = page.locator("#usage-strip");
  await expect
    .poll(() => named(strip))
    .toEqual(["pier-two", "north", "south", "+1"]);
  await strip.click();
  await expect(page.locator("#usage-details h4")).toHaveText([
    "pier-two",
    "north",
    "south",
    "harbour",
    "CPU",
    "Memory",
  ]);
});

test.describe("the usage strip on a tablet", () => {
  test.skip(({ isMobile }) => isMobile, "a phone has the usage line");
  test.use({ viewport: TABLET, hasTouch: true });

  /* The strip of a tablet has room for two accounts, so those after them are only counted. North
     and south are in use, which puts them first whatever their use. */
  const cases = [
    {
      name: "leaves the count of plain accounts untinted beside a red one",
      weeks: { north: 100, south: 40, harbour: 30 },
      mark: null,
      spoken: "1 more account.",
    },
    {
      name: "tints the count orange for a hidden account nearly used up",
      weeks: { north: 30, south: 40, harbour: 85 },
      mark: "+1 orange",
      spoken: "1 more account, nearly used up.",
    },
    {
      name: "tints the count red for a hidden account used up, over an orange one",
      weeks: { north: 30, south: 40, harbour: 85, "pier-two": 100 },
      mark: "+2 red",
      spoken: "2 more accounts, at least one used up.",
    },
  ];
  for (const { name, weeks, mark, spoken } of cases)
    test(name, async ({ page }) => {
      const listed = Object.entries(weeks).map(([label, percent]) =>
        account(label, {
          sevenDay: windowOf(percent, 3 * HOUR),
          ...(label === "north" || label === "south"
            ? { active: true, roseSecondsAgo: 30 }
            : {}),
        }),
      );
      await open(page, "/", {
        usage: usageReply(listed, { warnAtPercent: 80 }),
      });
      const strip = page.locator("#usage-strip");
      const count = strip.locator(".usage-more");
      await expect(count).toHaveText(`+${listed.length - 2}`);

      expect(
        (await tinted(strip)).filter((words) => words.startsWith("+")),
      ).toEqual(mark ? [mark] : []);
      await expect(
        strip.locator(".visually-hidden", { hasText: "more account" }),
      ).toHaveText(spoken);
      /* A tinted count differs by a shape too: a ring in its ink, inside its ground. Nothing is
         spread around the ground or clipped off it. */
      const ink = await count.evaluate(
        (element) => getComputedStyle(element).color,
      );
      await expect(count).toHaveCSS(
        "box-shadow",
        mark ? `${ink} 0px 0px 0px 1px inset` : "none",
      );
      await expect(count).toHaveCSS("clip-path", "none");
      expect(await boxes(strip)).toEqual(await unmarkedBoxes(strip));
    });

  test("goes while a keyboard is open and comes back, and moves neither the reader nor the terminal twice", async ({
    page,
    sessions,
    terminal,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    await Resources.answer(page);
    const { sid } = await sessions.add({ items: shelves() });
    await openControl(page, terminal, sid);
    const strip = page.locator("#usage-strip");
    const overview = page.locator("#main-scroll");
    const message = page.locator(
      '.message-box[data-place="control"] .message-text',
    );
    const row = rowOf(page, "shelf-10");
    const size = () => {
      const { cols, rows } = terminal.frames("fit").at(-1)!;
      return { cols: Number(cols), rows: Number(rows) };
    };
    const fitted = async (count: number) => {
      await runUntil(
        page,
        `the terminal has asked for ${count} sizes`,
        () => terminal.frames("fit").length >= count,
      );
      await page.clock.runFor(SETTLED_MS);
      expect(terminal.frames("fit")).toHaveLength(count);
    };
    await page.clock.runFor(SETTLED_MS);
    await expect(strip).toBeVisible();
    const whole = size();
    await scrollRowTo(overview, row, 200);
    /* The row stays where it is on the screen, although the pane around it moves up and down. */
    const place = async () => (await rectangleOf(row)).top;
    const before = await place();

    await message.tap();
    await keyboard.leaves({ height: 480, top: 0 });
    await fitted(2);
    await expect(strip).toBeHidden();
    expect(size().rows).toBeLessThan(whole.rows);
    expect(await place()).toBeCloseTo(before, 0);

    await keyboard.closes();
    await message.blur();
    await fitted(3);
    await expect(strip).toBeVisible();
    expect(size()).toEqual(whole);
    expect(await place()).toBeCloseTo(before, 0);
  });
});

test("asks nothing while it is hidden, and for the usage at most once a minute", async ({
  page,
}) => {
  const resources = await open(page, "/");
  const { asked } = resources;
  await expect.poll(() => asked).toEqual({ usage: 1, machine: 1 });
  const setHidden = (hidden: boolean) =>
    page.evaluate((hidden) => {
      Object.defineProperty(document, "hidden", {
        configurable: true,
        get: () => hidden,
      });
      document.dispatchEvent(new Event("visibilitychange"));
    }, hidden);
  /* The page's clock goes on until the machine is asked, which is every few seconds. */
  const asksAgain = async () => {
    const before = asked.machine;
    await expect
      .poll(
        async () => {
          await page.clock.runFor(1000);
          return asked.machine;
        },
        { intervals: [10] },
      )
      .toBeGreaterThan(before);
  };
  const elapsed = () => page.evaluate((from) => Date.now() - from, +NOW);

  while ((await elapsed()) < 2 * MINUTE) await asksAgain();
  expect(asked.usage).toBeGreaterThan(1);
  expect(asked.usage).toBeLessThanOrEqual(
    1 + Math.floor((await elapsed()) / MINUTE),
  );

  await setHidden(true);
  /* An answer on its way still arrives. */
  await page.clock.runFor(1000);
  const hidden = { ...asked };
  await page.clock.runFor(5 * MINUTE);
  expect(asked).toEqual(hidden);

  await setHidden(false);
  await expect.poll(() => asked.usage).toBe(hidden.usage + 1);
  await expect.poll(() => asked.machine).toBeGreaterThan(hidden.machine);
  const seen = asked.usage;
  await setHidden(true);
  await setHidden(false);
  await asksAgain();
  expect(asked.usage).toBe(seen);
});

/* The strip of a desk or the line of a phone's sessions page, with one session on the board. */
async function openResources(
  page: Page,
  sessions: TestSessions,
  isMobile: boolean,
  answers: Parameters<typeof Resources.answer>[1] = {},
): Promise<{ resources: Resources; part: Locator; sid: string }> {
  const { sid } = await sessions.add();
  const resources = await open(page, `/#${sid}`, answers);
  if (isMobile) await backToList(page);
  const part = page.locator(isMobile ? "#usage-line" : "#usage-strip");
  return { resources, part, sid };
}

test.describe("the usage line", () => {
  test.skip(({ isMobile }) => !isMobile, "a desk has the usage strip");

  test("is the first thing of the sessions page, of one height, and in no session", async ({
    page,
    sessions,
  }) => {
    const old = { status: "stale", ageSeconds: 3600 };
    const active = { active: true, roseSecondsAgo: 30 };
    const { resources, part, sid } = await openResources(page, sessions, true, {
      usage: usageReply(accounts(1)),
    });
    await expect(part).toContainText("north");
    const height = (await rectangleOf(part)).height;
    const { left, right } = await rectangleOf(part);
    expect([left, PHONE.width - right]).toEqual([12, 12]);
    expect((await rectangleOf(part)).bottom).toBeLessThanOrEqual(
      (await rectangleOf(page.locator("#tabs"))).top,
    );

    for (const font of ["the usual font", "the wide font"]) {
      if (font === "the wide font") await useWideFont(page);
      for (const count of [0, 1, 2, 8]) {
        for (const age of ["current", "old"]) {
          const listed = accounts(count).map((one) => ({
            ...one,
            ...(age === "old" ? old : {}),
            ...(count === 2 ? active : {}),
          }));
          resources.usage = usageReply(listed, {
            state: count ? "ok" : "no_accounts",
          });
          await page.clock.runFor(MINUTE);
          /* So long a leap ends a read of the board that is on its way, and the machine has no
             figures until the next read is answered. */
          await expect
            .poll(
              async () => {
                await page.clock.runFor(500);
                return part.textContent();
              },
              { intervals: [10] },
            )
            .toContain("This PC");
          /* An old reading's age stands where the count of the other accounts does. */
          let rest: string[] = [];
          if (count > 1) rest = [`+${count - 1} more`];
          if (count && age === "old") rest = ["1 h ago"];
          for (const size of [PHONE, SMALL_PHONE, NARROW_PHONE]) {
            await resizeTo(page, size);
            const where = `${count} ${age} accounts at ${size.width} px in ${font}`;
            await expect
              .poll(async () =>
                (await part.locator(".usage-rest").allTextContents()).map(
                  plainSpaces,
                ),
              )
              .toEqual(rest);
            await expect(part, where).toContainText(
              count ? "north" : "no accounts in cswap",
            );
            expect((await rectangleOf(part)).height, where).toBe(height);
            expect(await crowding(part), where).toEqual([]);
            expect.soft(await shrunkBesideRoom(part, 30), where).toEqual([]);
            expect.soft(await cutBesideBars(part, 12), where).toEqual([]);
            const host = await scrollOf(part.getByText("This PC"));
            expect(host.width, where).toBeLessThanOrEqual(host.visibleWidth);
            const { width, visibleWidth } = await scrollOf(
              page.locator("html"),
            );
            expect(width, where).toBeLessThanOrEqual(visibleWidth);
          }
        }
      }
    }

    await rowOfSession(page, sid).click();
    await expect(backButton(page)).toBeVisible();
    await expect(part).toBeHidden();
  });

  test("shows the account in use, however far it is from its limits, and counts the others", async ({
    page,
    sessions,
  }) => {
    const { resources, part } = await openResources(page, sessions, true);
    await resizeTo(page, SMALL_PHONE);
    await expect(part).toContainText("north");
    const height = (await rectangleOf(part)).height;
    resources.usage = usageReply(lastInUse(2));
    await page.clock.runFor(MINUTE);

    for (const font of ["the usual font", "the wide font"]) {
      if (font === "the wide font") await useWideFont(page);
      await expect(
        part.locator(".usage-name:not(.usage-host)"),
        font,
      ).toHaveText("south");
      await expect(part.locator(".usage-dot"), font).toBeVisible();
      await expect(part.locator(".usage-rest"), font).toHaveText("+1 more");
      await expect(part, font).toHaveAccessibleName(
        /^Usage\. south: active, .*\. 1 more account\./,
      );
      expect((await rectangleOf(part)).height, font).toBe(height);
      expect(await crowding(part), font).toEqual([]);
      expect.soft(await cutBesideBars(part, 12), font).toEqual([]);
    }
  });

  test("has the whole name of the account in use, which gives way after all else in its row", async ({
    page,
    sessions,
  }) => {
    const { resources, part } = await openResources(page, sessions, true);
    await resizeTo(page, SMALL_PHONE);
    await expect(part).toContainText("north");
    const height = (await rectangleOf(part)).height;
    resources.usage = usageReply(
      lastInUse(2).map((one) =>
        one.active ? { ...one, label: "pier-two-long" } : one,
      ),
    );
    await page.clock.runFor(MINUTE);
    await expect(part).toContainText("pier-two-long");

    for (const font of ["the usual font", "the wide font"]) {
      if (font === "the wide font") await useWideFont(page);
      for (const size of [PHONE, SMALL_PHONE, { width: 320, height: 568 }]) {
        await resizeTo(page, size);
        const where = `${size.width} px in ${font}`;
        const column = await labelColumn(part);
        const figures = JSON.stringify(column);
        if (font === "the usual font" && size.width >= SMALL_PHONE.width)
          expect.soft(column.isCut, `${where}: ${figures}`).toBe(false);
        if (column.isCut && column.wordsWidth <= column.cap) {
          expect
            .soft(Math.max(...column.bars), `${where}: ${figures}`)
            .toBeLessThanOrEqual(12.5);
          expect.soft(column.isRestShort, `${where}: ${figures}`).toBe(true);
        }
        expect
          .soft(column.starts[0], `${where}: ${figures}`)
          .toBeCloseTo(column.starts[1]!, 1);
        expect((await rectangleOf(part)).height, where).toBe(height);
        expect(await crowding(part), where).toEqual([]);
      }
    }
  });

  test("cuts a name beyond a third of its row, and still says the whole of it", async ({
    page,
    sessions,
  }) => {
    const label = "pier-two-long-of-the-northern-quay";
    const { part } = await openResources(page, sessions, true, {
      usage: usageReply([
        account(label, { active: true, roseSecondsAgo: 30 }),
        account("north"),
      ]),
    });
    await resizeTo(page, SMALL_PHONE);
    await expect(part).toContainText(label);

    const column = await labelColumn(part);
    expect(column.isCut).toBe(true);
    expect(column.width).toBeCloseTo(column.cap, 0);
    await expect(part).toHaveAccessibleName(
      new RegExp(`^Usage\\. ${label}: active, `),
    );
    expect(await crowding(part)).toEqual([]);
  });

  test("cuts no figure and no age of an old reading on a narrow phone", async ({
    page,
    sessions,
  }) => {
    const readAnHourAgo = (fields: Partial<UsageAccount> = {}) => {
      const old = { status: "stale", ageSeconds: 3600, ...fields };
      return usageReply([
        account("pier-two-long", {
          ...old,
          active: true,
          roseSecondsAgo: 30,
        }),
        account("north", old),
      ]);
    };
    /* Used up, so that each figure is as wide as a figure gets. */
    const usedUp = {
      fiveHour: windowOf(100, HOUR),
      sevenDay: windowOf(100, HOUR),
    };
    const { resources, part } = await openResources(page, sessions, true, {
      usage: readAnHourAgo(usedUp),
    });
    await expect(part).toContainText("1 h ago");

    const fits = async (font: string) => {
      for (const size of [
        PHONE,
        SMALL_PHONE,
        NARROW_PHONE,
        { width: 320, height: 568 },
      ]) {
        await resizeTo(page, size);
        const where = `${size.width} px in ${font}`;
        expect(await crowding(part), where).toEqual([]);
      }
    };
    await fits("the usual font");

    /* The wide font is wider than any a phone has, and takes the figures of a part of a window. */
    resources.usage = readAnHourAgo();
    await page.clock.runFor(MINUTE);
    await expect(part).toContainText("38%");
    await useWideFont(page);
    await fits("the wide font");
  });

  test("stands above the row of the deploys, whose own page has no session's figure", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add();
    const queue = await DeployQueue.of(page);
    queue.entries = [deployEntry(41)];
    await open(page, "/", {
      machine: machineReply({ sessions: [measured(sid, 24)] }),
    });
    const parts = [
      "#usage-line",
      "#deploys-row",
      `#tab-list > :has([id="tab-${sid}"])`,
    ].map((selector) => page.locator(selector));
    for (const part of parts) await expect(part).toBeVisible();
    const [line, deploys, group] = await Promise.all(parts.map(rectangleOf));
    expect(line!.bottom).toBeLessThanOrEqual(deploys!.top);
    expect(deploys!.bottom).toBeLessThanOrEqual(group!.top);

    const figure = page.locator("#phone-bar .head-figure");
    await rowOfSession(page, sid).click();
    await expect(figure).toHaveCount(1);
    await backToList(page);
    await page.locator("#tab-deploys").click();
    await expect(page.locator("#bar-name")).toHaveText("Deploys");
    await expect(figure).toHaveCount(0);
  });
});

test("is the only thing open over the deploys, and leaves them where they were", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone's deploys have no usage beside them");
  const { sid } = await sessions.add();
  const queue = await DeployQueue.of(page);
  queue.entries = [deployEntry(41)];
  queue.offers = [deployOffer(sid, 42)];
  await open(page, "/#deploys");
  const strip = page.locator("#usage-strip");
  const details = page.locator("#usage-details");
  const entry = page.locator("#deploy-entry");
  const form = page.locator("#deploy-form");

  await page.locator("#deploy-row-ferry-41").click();
  await expect(entry).toBeVisible();
  const { left, top } = await rectangleOf(strip);
  const pressAtStrip = () => page.mouse.click(left + 20, top + 20);
  /* The first press only closes what lies over the page. */
  await pressAtStrip();
  await expect(entry).toBeHidden();
  await expect(page).toHaveURL(/#deploys$/);
  await expect(details).toBeHidden();
  await pressAtStrip();
  await expect(details).toBeVisible();
  await page.goBack();
  await expect(details).toBeHidden();
  await expect(entry).toBeHidden();
  await expect(page).toHaveURL(/#deploys$/);

  await pressAtStrip();
  await expect(details).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(details).toBeHidden();
  await expect(strip).toBeFocused();
  await page.getByRole("button", { name: "Deploy ferry-times#42" }).click();
  await expect(form).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(form).toBeHidden();
  await expect(details).toBeHidden();
  await expect(page.locator("#deploys-place")).toBeVisible();
  await expect(page).toHaveURL(/#deploys$/);
});

/* Holds the answers of a route back until the case lets them go. */
async function holdBack(page: Page, name: "usage" | "machine") {
  const gate = Promise.withResolvers<void>();
  await page.route(`**/api/${name}`, async (route) => {
    await gate.promise;
    await route.fallback();
  });
  return () => gate.resolve();
}

test("moves nothing when an answer arrives, changes, grows old or marks an account", async ({
  page,
  sessions,
  isMobile,
}) => {
  const [first, second] = await sessions.addAll([
    { title: "Restocking the travelling shelf of the branch on the hill" },
    {},
  ]);
  await page.clock.install({ time: NOW });
  const resources = await Resources.answer(page, {
    machine: machineReply({ sessions: [measured(first.sid, 6, 1.4)] }),
  });
  const releaseUsage = await holdBack(page, "usage");
  const releaseMachine = await holdBack(page, "machine");
  await page.goto(`/#${first.sid}`);
  if (isMobile) await backToList(page);
  const part = page.locator(isMobile ? "#usage-line" : "#usage-strip");
  const figure = rowOfSession(page, first.sid).locator(".session-figure");
  await expect(rowOfSession(page, second.sid)).toBeVisible();
  await expect(part).toBeVisible();

  const places = () =>
    Promise.all(
      [
        part,
        page.locator("#tabs"),
        ...[first, second].flatMap(({ sid }) => [
          rowOfSession(page, sid),
          rowOfSession(page, sid).locator(".grouped-title"),
        ]),
      ].map(rectangleOf),
    );
  const before = await places();
  const stays = async (when: string) => {
    expect(await places(), when).toEqual(before);
    expect(await crowding(part), when).toEqual([]);
  };
  const usageTells = async (
    listed: UsageAccount[],
    words: string,
    fields: Parameters<typeof usageReply>[1] = {},
  ) => {
    resources.usage = usageReply(listed, fields);
    await page.clock.runFor(MINUTE);
    await expect(part).toContainText(words);
    await stays(words);
  };

  releaseUsage();
  await expect(part).toContainText("north");
  await stays("the usage has arrived");
  /* The figure's room is held before its first answer. */
  await expect(figure).toHaveCount(1);
  releaseMachine();
  await expect(figure).toContainText("6%");
  await expect(part).toContainText("42%");
  await stays("the machine has arrived");

  resources.machine = machineReply({
    history: [100, 100],
    usedGib: 15.9,
    sessions: [measured(first.sid, 100, 99.9)],
  });
  await page.clock.runFor(MINUTE);
  await expect(figure).toContainText("100%");
  await stays("the machine has other figures");

  const active = { active: true, roseSecondsAgo: 30 };
  const marks = part.locator(".usage-active");
  const [north, south] = accounts(2) as [UsageAccount, UsageAccount];
  await usageTells([{ ...north, ...active }, south], "north: active");
  await expect(marks).toHaveCount(1);
  await usageTells(
    [
      { ...north, ...active },
      { ...south, ...active },
    ],
    "north: active",
  );
  await expect(marks).toHaveCount(isMobile ? 1 : 2);
  await usageTells(
    [{ ...north, fiveHour: windowOf(55, HOUR) }, south],
    "south",
  );
  await expect(marks).toHaveCount(0);
  /* Said to be active, by a rise that is older than the server's window: not known. */
  await usageTells(
    [{ ...north, active: true, roseSecondsAgo: 3600 }, south],
    "99%",
  );
  await expect(marks).toHaveCount(0);
  await usageTells([{ ...north, ...active }, south], "99%", {
    activeWithinMinutes: undefined,
  });
  await expect(marks).toHaveCount(0);

  await usageTells(
    [account("north", { status: "stale", ageSeconds: 3600 })],
    "1 h ago",
  );
});

/* The boxes of a row and of what stands in it, and of the figure the words end with. */
function rowShape(row: Locator) {
  return row.evaluate((element) => {
    const box = (part: Element) => {
      const { left, top, width, height } = part.getBoundingClientRect();
      return { left, top, width, height };
    };
    const lines = (part: Element) => {
      const range = document.createRange();
      range.selectNodeContents(part);
      return [...range.getClientRects()].map(({ left, top }) => [left, top]);
    };
    const words = element.querySelectorAll(
      ".grouped-title, .grouped-line-words, .grouped-line .line-part",
    );
    return {
      row: box(element),
      words: [...words].map((part) => [box(part), lines(part)]),
    };
  });
}

/* What of a row a figure could narrow or push down. */
function titleRoom(row: Locator) {
  return row.evaluate((element) => {
    const title = element.querySelector(".grouped-title")!;
    return {
      title: title.getBoundingClientRect().width,
      row: element.getBoundingClientRect().height,
    };
  });
}

test("gives a row its figure without taking from the title, and keeps the row still as it grows", async ({
  page,
  sessions,
  board,
  isMobile,
}) => {
  const long =
    "Restocking the travelling shelf of the branch on the hill before spring";
  /* The first is the row with the least room: a long title, a count, a colour tag, a paused
     session and a silenced one. */
  const [tightest, stopped, plain, over] = await sessions.addAll([
    {
      title: long,
      items: {
        "loan-period": { kind: "decision", title: "How long is a loan?" },
      },
    },
    { title: "Counting the late returns" },
    { title: "Mending the reading lamp" },
    { title: "Closing the lending desk", ended: true },
  ]);
  await giveTag(board, tightest.sid, "teal");
  /* A tag keeps the ended one in the list. */
  await giveTag(board, over.sid, "sky");
  const replies = await BoardReplies.of(page);
  /* So long ago that no time in a row's words becomes another within the next half minute. */
  const setBack = (now: number) => {
    const since = new Date(now - 20 * MINUTE - 10_000).toISOString();
    replies.change((reply) => {
      changeSession(reply, tightest.sid, {
        silenced: { since },
        pause: {
          state: "paused",
          forced: false,
          words: "Paused",
          askedAt: since,
          pausedAt: since,
        },
      });
      changeSession(reply, stopped.sid, {
        derivedState: {
          state: "your_turn",
          reason: "error",
          errorKind: "rate_limit",
          since,
        },
      });
    });
  };
  setBack(NOW.getTime());
  /* With the terminal closed the list is never a rail, which has no rows. */
  await page.addInitScript(() =>
    localStorage.setItem("agent-board.terminal", "closed"),
  );
  await page.clock.install({ time: NOW });
  const resources = await Resources.answer(page, { machine: MISSING });
  await page.goto(`/#${plain.sid}`);
  if (isMobile) await backToList(page);

  const running = [tightest, stopped, plain];
  const rows = running.map(({ sid }) => rowOfSession(page, sid));
  const figures = rows.map((row) => row.locator(".session-figure"));
  const paused = rows[0]!.getByRole("img", { name: "paused", exact: true });
  const shapes = () => Promise.all(rows.map(rowShape));
  const show = async (font: string, machine: MachineReply | typeof MISSING) => {
    resources.machine = machine;
    setBack(await page.evaluate(() => Date.now()));
    await page.reload();
    if (font === "the wide font") await useWideFont(page);
    for (const row of rows) await expect(row).toBeVisible();
    await expect(paused).toBeVisible();
  };
  const reading = (percent: number, gib: number) =>
    machineReply({
      sessions: [...running, over].map(({ sid }) =>
        measured(sid, percent, gib),
      ),
    });

  for (const font of ["the usual font", "the wide font"]) {
    await show(font, MISSING);
    await expect(figures[0]!).toHaveCount(0);
    const bare = await Promise.all(rows.map(titleRoom));

    await show(font, reading(6, 1.4));
    for (const figure of figures) await expect(figure).toContainText("6%");
    const small = await shapes();
    const held = await Promise.all(rows.map(titleRoom));
    for (const [index, row] of rows.entries()) {
      const about = `row ${index} in ${font}`;
      expect(held[index]!.title, about).toBe(bare[index]!.title);
      const line = row.locator(".grouped-line").filter({
        has: page.locator(".session-figure"),
      });
      const lineBox = await rectangleOf(line);
      const figureBox = await rectangleOf(figures[index]!);
      expect(figureBox.right, about).toBeCloseTo(lineBox.right, 0);
      /* At the end of the first line of words, or below them where a time with the word before it
         leaves the figure no room. */
      const times = await line
        .locator(".line-part-held")
        .evaluateAll((held) =>
          held.map((part) => part.getBoundingClientRect().width),
        );
      const isBeside =
        Math.max(...times) + figureBox.width <= lineBox.width - 8;
      if (isBeside) expect(figureBox.top, about).toBeCloseTo(lineBox.top, 0);
      else expect(figureBox.bottom, about).toBeCloseTo(lineBox.bottom, 0);
    }
    /* The wide font leaves no phone the room for these words and the figure on one line. */
    if (isMobile && font === "the usual font")
      expect(held[2]!.row, font).toBe(bare[2]!.row);

    resources.machine = reading(100, 99.9);
    await page.clock.runFor(10_000);
    for (const figure of figures) await expect(figure).toContainText("100%");
    expect(await shapes(), font).toEqual(small);

    const usual = page.viewportSize()!;
    const sizes = isMobile
      ? [usual, SMALL_PHONE, NARROW_PHONE]
      : [DESK, TABLET, NARROWEST];
    for (const size of sizes) {
      await resizeTo(page, size);
      const where = `${size.width} px in ${font}`;
      for (const row of rows) {
        expect.soft(await brokenTimes(row), where).toEqual([]);
        expect(await crowding(row), where).toEqual([]);
      }
    }
    await resizeTo(page, usual);
  }

  await page.locator("#ended-toggle").click();
  await expect(rowOfSession(page, over.sid)).toBeVisible();
  await expect(
    rowOfSession(page, over.sid).locator(".session-figure"),
  ).toHaveCount(0);
});

/* How much of a head's figure is seen in the room that the head has for it. */
function sightOf(figure: Locator): Promise<"whole" | "none" | "cut"> {
  return figure.evaluate((element) => {
    const text = document
      .createTreeWalker(element, NodeFilter.SHOW_TEXT)
      .nextNode()!;
    const range = document.createRange();
    range.selectNodeContents(text);
    const drawn = range.getBoundingClientRect();
    /* The box of the letters is a little taller than their line. */
    const line = element.firstElementChild!.getBoundingClientRect();
    const room = element.getBoundingClientRect();
    if (line.top >= room.bottom - 0.5 || room.width < 0.5) return "none";
    return drawn.right <= room.right + 0.5 && line.bottom <= room.bottom + 0.5
      ? "whole"
      : "cut";
  });
}

/* Whether what stands before a head's figure on its line leaves room for the widest one. */
function hasRoomFor(figure: Locator): Promise<boolean> {
  return figure.evaluate((element) => {
    const widest = element.firstElementChild!;
    const needed =
      widest.getBoundingClientRect().width +
      parseFloat(getComputedStyle(widest).marginLeft);
    const line = element.parentElement!.getBoundingClientRect();
    const words = element.previousElementSibling!.getBoundingClientRect();
    return line.right - words.right >= needed - 0.5;
  });
}

test("shows the head's figure whole or not at all, and no figure moves what stands about it", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({
    title: "Restocking the travelling shelf of the branch on the hill",
  });
  const pauseOf = (state: string, words: string) => (since: string) => ({
    pause: {
      state,
      forced: false,
      words,
      askedAt: since,
      pausedAt: state === "paused" ? since : null,
    },
  });
  /* A button stands after the state of the first two. */
  const states = {
    paused: pauseOf("paused", "Paused"),
    pausing: pauseOf("pausing", "Pausing…"),
    working: (since: string) => ({ derivedState: { state: "working", since } }),
    stopped: (since: string) => ({
      derivedState: {
        state: "your_turn",
        reason: "error",
        errorKind: "rate_limit",
        since,
      },
    }),
  };
  const replies = await BoardReplies.of(page);
  const resources = await open(page, `/#${sid}`, { machine: MISSING });
  const state = page.locator(
    isMobile ? "#bar-state .bar-label" : "#session .state-said",
  );
  const resume = page.locator("#session .state-line .btn");
  const figure = page.locator(
    isMobile ? "#bar-state .head-figure" : "#session .head-figure",
  );
  const sizes = isMobile
    ? [PHONE, SMALL_PHONE, NARROW_PHONE, NARROWER_THAN_ANY]
    : [DESK, THREE_PLACES, TABLET, NARROWEST];
  const atEachSize = async <T>(read: () => Promise<T>): Promise<T[]> => {
    const seen: T[] = [];
    for (const size of sizes) {
      await resizeTo(page, size);
      seen.push(await read());
    }
    return seen;
  };
  const reading = (percent: number, gib: number) =>
    machineReply({ sessions: [measured(sid, percent, gib)] });

  for (const font of ["the usual font", "the wide font"]) {
    for (const [name, fieldsOf] of Object.entries(states)) {
      const hasButton = !isMobile && name.startsWith("paus");
      const load = async (machine: MachineReply | typeof MISSING) => {
        const now = await page.evaluate(() => Date.now());
        /* No time in the state becomes another within the next half minute. */
        const since = new Date(now - 4 * MINUTE - 10_000).toISOString();
        replies.change((reply) => changeSession(reply, sid, fieldsOf(since)));
        resources.machine = machine;
        await page.reload();
        if (font === "the wide font") await useWideFont(page);
        await expect(state).toContainText(name, { ignoreCase: true });
        if (hasButton) await expect(resume).toBeVisible();
      };
      const placesOf = async () => ({
        state: await rectangleOf(state),
        resume: hasButton ? await rectangleOf(resume) : undefined,
      });
      const about = `${name} in ${font}`;

      await load(MISSING);
      await expect(figure, about).toHaveCount(0);
      const bare = await atEachSize(placesOf);

      const withFigure = () =>
        atEachSize(async () => ({
          places: await placesOf(),
          sight: await sightOf(figure),
          hasRoom: await hasRoomFor(figure),
          said: await scrollOf(state),
        }));
      await load(reading(1, 0.1));
      await expect(figure, about).toContainText("1%");
      const small = await withFigure();
      resources.machine = reading(100, 99.9);
      await page.clock.runFor(10_000);
      await expect(figure, about).toContainText("100%");
      const long = await withFigure();

      for (const [index, size] of sizes.entries()) {
        const where = `${about} at ${size.width} px`;
        const { places, sight, said } = long[index]!;
        expect.soft(places, where).toEqual(small[index]!.places);
        expect.soft(sight, where).not.toBe("cut");
        expect.soft(sight, where).toBe(small[index]!.sight);
        expect.soft(places.state, where).toEqual(bare[index]!.state);
        /* What follows the figure stays on the line where it stood without one. */
        expect.soft(places.resume?.top, where).toBe(bare[index]!.resume?.top);
        expect.soft(said.width, where).toBeLessThanOrEqual(said.visibleWidth);
      }
      /* Nothing follows the figure of this state. Which sizes have the room depends on the font. */
      if (name === "working") {
        for (const [index, size] of sizes.entries())
          expect
            .soft(long[index]!.sight, `${about} at ${size.width} px`)
            .toBe(long[index]!.hasRoom ? "whole" : "none");
        /* With room to spare in any font, so that the figure is surely seen once. */
        await figure.evaluate((element) => {
          element.parentElement!.style.width = "600px";
        });
        expect(await sightOf(figure), about).toBe("whole");
      }
    }
  }
});

/* Where the words of an element stand, whatever its own box is. */
function wordsBox(part: Locator) {
  return part.evaluate((element) => {
    const range = document.createRange();
    range.selectNodeContents(element);
    const { right, bottom } = range.getBoundingClientRect();
    return { right, bottom };
  });
}

/* Each row of a limit in the details keeps its parts beside one another, inside the view. */
function crowdedLimits(body: Locator) {
  return body.evaluate((element) => {
    const outer = element.getBoundingClientRect();
    return [...element.querySelectorAll(".usage-limit")].flatMap((row) => {
      const boxes = [...row.children]
        .map((child) => child.getBoundingClientRect())
        .filter((box) => box.width > 1);
      return boxes.some(
        (box, index) =>
          box.right > outer.right + 0.5 ||
          (index > 0 && box.left < boxes[index - 1]!.right - 0.5),
      )
        ? [row.textContent]
        : [];
    });
  });
}

test("tells everything in a view of its own, and keeps the reader's place in it", async ({
  page,
  sessions,
  isMobile,
}) => {
  const added = await sessions.addAll(
    Array.from({ length: 12 }, (_, index) => ({
      title: `Cataloguing crate number ${index + 1} of the donated books`,
    })),
  );
  const list = added.map(({ sid }, index) => measured(sid, 24 - index, 1));
  const whole = (history: (number | null)[]) =>
    machineReply({
      history,
      sessions: list,
      other: { cpuPercent: 3, memoryBytes: 2 * GIB },
    });
  const [north, south] = accounts(2) as [UsageAccount, UsageAccount];
  const resources = await open(page, "/", {
    usage: usageReply([
      { ...north, active: true, roseSecondsAgo: 30 },
      south,
      account("harbour", { status: "sign_in_needed" }),
    ]),
    machine: whole([20, 30, null, null, null, null, 40, 45]),
  });
  const part = page.locator(isMobile ? "#usage-line" : "#usage-strip");
  const details = page.locator("#usage-details");
  const body = details.locator(".pane-body");
  const openDetails = async () => {
    await part.click();
    await expect(details).toBeVisible();
  };
  const isClosed = async () => {
    await expect(details).toBeHidden();
    await expect(part).toBeFocused();
  };

  await openDetails();
  await expect(details.getByRole("heading", { level: 2 })).toHaveText(
    "Usage and this PC",
  );
  await expect(details.getByRole("heading", { level: 3 })).toHaveText([
    "Subscriptions",
    "This PC, the last 5 minutes",
    "Sessions by use",
  ]);
  await expect(details.locator("h4")).toHaveText([
    "north",
    "south",
    "harbour",
    "CPU",
    "Memory",
  ]);
  await expect(body).toContainText("active · use last rose");
  /* The words of an account that is active stand beside its name as those of any other do. */
  const [ofActive, ofOther] = await Promise.all(
    ["north", "south"].map((name) =>
      details
        .locator(".usage-account-head", { hasText: name })
        .evaluate(
          (head) =>
            head.querySelector(".usage-activity")!.getBoundingClientRect().top -
            head.querySelector("h4")!.getBoundingClientRect().top,
        ),
    ),
  );
  expect(ofActive).toBeCloseTo(ofOther!, 0);
  await expect(body).toContainText("sign in again in cswap");
  await expect(details.locator(".pane-foot")).toContainText("Usage read");
  await expect(details.locator(".pane-foot")).toContainText("Active:");
  /* Every session and what is none of theirs, under the line of names. */
  await expect(details.locator(".usage-use")).toHaveCount(14);
  await expect(details.locator(".usage-use").nth(1)).toContainText(
    "crate number 1 ",
  );
  await expect(details.locator(".usage-use").last()).toContainText(
    "Other on this PC",
  );
  const plots = details.locator(".usage-plot-box");
  await expect(plots.first().locator("polyline")).toHaveCount(2);
  for (const plot of await plots.all()) {
    const box = await rectangleOf(plot);
    const drawing = await rectangleOf(plot.locator("svg"));
    expect(drawing.width).toBeCloseTo(box.width, 0);
  }

  const sizes = isMobile ? [PHONE, NARROW_PHONE] : [DESK, NARROWEST];
  for (const size of sizes) {
    await resizeTo(page, size);
    expect(await crowdedLimits(body)).toEqual([]);
    for (const scrolled of [body, page.locator("html")]) {
      const { width, visibleWidth } = await scrollOf(scrolled);
      expect(width).toBeLessThanOrEqual(visibleWidth);
    }
    const box = await rectangleOf(details);
    expect(box.height).toBeLessThanOrEqual(size.height - (isMobile ? 0 : 88));
    if (!isMobile) expect(box.top).toBe(64);
  }
  await resizeTo(page, sizes[0]!);
  const memoryHead = details
    .locator(".usage-use-head")
    .getByText("Memory", { exact: true });
  const memory = details
    .locator(".usage-use")
    .nth(1)
    .locator(":scope > *")
    .last();
  expect
    .soft((await wordsBox(memoryHead)).right)
    .toBeCloseTo((await wordsBox(memory)).right, 0);

  /* The keys reach what does not fit. */
  await page.keyboard.press("Tab");
  await expect(body).toBeFocused();
  await page.keyboard.press("End");
  /* The browser scrolls there smoothly: a place set before it arrives would not hold. */
  await expect
    .poll(() =>
      body.evaluate(
        (element) =>
          element.scrollHeight - element.clientHeight - element.scrollTop,
      ),
    )
    .toBeLessThan(1);

  await body.evaluate((element) => (element.scrollTop = 120));
  resources.usage = usageReply([
    {
      ...north,
      active: true,
      roseSecondsAgo: 30,
      fiveHour: windowOf(97, HOUR),
    },
    south,
    account("harbour", { status: "sign_in_needed" }),
  ]);
  resources.machine = whole([50, 60, 70]);
  await page.clock.runFor(MINUTE);
  await expect(body).toContainText("97%");
  await expect(body).toContainText("70%");
  expect(await body.evaluate((element) => element.scrollTop)).toBe(120);
  resources.machine = MEASURING_MACHINE;
  await page.clock.runFor(MINUTE);
  await expect(details.locator(".usage-plot-words").first()).toContainText(
    "measuring",
  );
  /* Clear of the line at half of the plot. */
  const plotBox = await rectangleOf(plots.first());
  expect
    .soft((await wordsBox(details.locator(".usage-plot-words").first())).bottom)
    .toBeLessThan((plotBox.top + plotBox.bottom) / 2);

  await details.getByRole("button", { name: "Close" }).click();
  await isClosed();
  /* It opens at its top again. */
  await openDetails();
  expect(await body.evaluate((element) => element.scrollTop)).toBe(0);
  await page.keyboard.press("Escape");
  await isClosed();
  await openDetails();
  await page.mouse.click(8, 8);
  await isClosed();
  const url = page.url();
  await openDetails();
  await page.goBack();
  await isClosed();
  expect(page.url()).toBe(url);

  /* What opened it has gone with the layout: the focus is not lost. */
  await openDetails();
  await page.setViewportSize(isMobile ? DESK : PHONE);
  await page.keyboard.press("Escape");
  await expect(details).toBeHidden();
  /* A phone's session page has no settings button; the way back takes its place. */
  const fallback = isMobile ? page.locator("#settings-open") : backButton(page);
  await expect(fallback).toBeFocused();

  /* Nor when it goes after the view has closed and given the focus back to it. */
  await page.setViewportSize(sizes[0]!);
  if (isMobile) await backToList(page);
  await openDetails();
  await page.keyboard.press("Escape");
  await isClosed();
  await page.setViewportSize(isMobile ? DESK : PHONE);
  await expect(part).toBeHidden();
  await expect(fallback).toBeFocused();

  /* The other views stand where they did, in the middle of a wide window. */
  await page.setViewportSize(DESK);
  await page.locator("#settings-open").click();
  const settings = await rectangleOf(page.locator("#settings"));
  expect(settings.top + settings.height / 2).toBeCloseTo(DESK.height / 2, 0);
});

test("keeps the labels of a plot's scale whole and beside its curve", async ({
  page,
  isMobile,
}) => {
  const resources = await open(page, "/", { machine: MEASURING_MACHINE });
  await page.locator(isMobile ? "#usage-line" : "#usage-strip").click();
  const details = page.locator("#usage-details");
  const areas = details.locator(".usage-plot-box");
  await expect(areas).toHaveCount(2);
  /* Where the curves stand across the view; the figure of the moment moves them down. */
  const across = async () =>
    (await Promise.all((await areas.all()).map(rectangleOf))).map(
      ({ left, width }) => ({ left, width }),
    );
  const unscaled = await across();

  /* The longest labels that a machine of this size has. */
  resources.machine = machineReply({
    history: [100, 100],
    usedGib: 58.9,
    totalGib: 62.7,
  });
  await page.clock.runFor(MINUTE);
  await expect(details.locator(".usage-scale")).toHaveText([
    "100%",
    "50%",
    "62.7 GiB",
    /GiB$/,
  ]);
  expect(await across()).toEqual(unscaled);

  const sizes = isMobile
    ? [PHONE, SMALL_PHONE, { width: 320, height: 568 }]
    : [DESK, NARROWEST];
  for (const font of ["the usual font", "the wide font"]) {
    if (font === "the wide font") await useWideFont(page);
    for (const size of sizes) {
      await resizeTo(page, size);
      expect
        .soft(await scaleFaults(details), `${size.width} px in ${font}`)
        .toEqual([]);
    }
  }
});

test("says each state of the usage and of the machine in place of its figures", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { resources, part } = await openResources(page, sessions, isMobile);
  await expect(part).toContainText("north");
  const height = (await rectangleOf(part)).height;
  const says = async (words: string | RegExp, where: string) => {
    await expect(part, where).toContainText(words);
    expect((await rectangleOf(part)).height, where).toBe(height);
    expect(await crowding(part), where).toEqual([]);
  };
  const usageSays = async (reply: UsageReply, words: string | RegExp) => {
    resources.usage = reply;
    await page.clock.runFor(MINUTE);
    await says(words, String(words));
  };

  const one = (fields: Parameters<typeof account>[1]) =>
    usageReply([account("north", fields)]);
  await usageSays(
    usageReply([], { state: "no_reading_yet" }),
    "no usage reading yet",
  );
  await usageSays(
    usageReply([], { state: "not_available", reason: "tool_not_found" }),
    "usage not available",
  );
  await usageSays(
    usageReply([account("north", { status: "stale", ageSeconds: 3600 })], {
      state: "stale",
    }),
    /1\sh\sago/,
  );
  await usageSays(
    usageReply([], { state: "no_accounts" }),
    "no accounts in cswap",
  );
  await usageSays(one({ status: "sign_in_needed" }), "sign in again in cswap");
  await usageSays(one({ fiveHour: { ended: true } }), "window ended");
  await usageSays(one({ fiveHour: windowOf(112, HOUR) }), "112%");
  /* A window whose reset passes while the page is open, without another answer. */
  await usageSays(one({ fiveHour: windowOf(41, 30 * MINUTE) }), "41%");
  const unanswered = (route: Route) => route.abort();
  await page.route("**/api/usage", unanswered);
  await page.clock.runFor(30 * MINUTE);
  await says("window ended", "after its reset");
  await page.unroute("**/api/usage", unanswered);

  const machineSays = async (reply: MachineReply, words: string | RegExp) => {
    resources.machine = reply;
    await page.clock.runFor(MINUTE);
    await says(words, String(words));
  };
  await machineSays(MEASURING_MACHINE, "measuring");
  await machineSays(
    { ...machineReply(), cpu: { state: "not_available", history: [] } },
    "not available",
  );
  /* A hole in the readings leaves one in the line. */
  await machineSays(
    machineReply({ history: [20, 30, null, null, null, null, 40, 45] }),
    "45%",
  );
  await expect(
    part.locator(".usage-graph").first().locator("polyline"),
  ).toHaveCount(2);

  /* A route that a server does not have takes its own figures off, and nothing else. */
  const reload = async () => {
    await page.reload();
    if (isMobile) await expect(page.locator("#tabs")).toBeVisible();
  };
  resources.usage = MISSING;
  resources.machine = machineReply();
  await reload();
  await expect(part).toContainText("CPU");
  await expect(part).not.toContainText("north");
  await says("CPU", "without the usage");

  resources.usage = { enabled: false };
  await reload();
  await expect(part).toContainText("CPU");
  await expect(part).not.toContainText("usage not");
  await says("CPU", "with the usage off");

  resources.usage = usageReply(accounts(1));
  resources.machine = UNMETERED_MACHINE;
  await reload();
  await expect(part).not.toContainText("CPU");
  await says("north", "without the machine");

  resources.usage = MISSING;
  resources.machine = MISSING;
  await reload();
  await expect(page.locator("#tabs")).toBeVisible();
  await expect(part).toBeHidden();
});
