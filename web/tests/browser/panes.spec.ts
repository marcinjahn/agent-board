/* The sessions list, the Overview and the Control view side by side from 900 px on, each of the
   outer two closing to a rail, and one view at a time below that. */

import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { openControl, runUntil } from "./control-view";
import { openPlace, openSessionMenu } from "./navigation";
import {
  closeSheet,
  openedSheet,
  openItem,
  rowOf,
  scrollRowTo,
  shelves,
} from "./overview";
import { PhoneKeyboard } from "./phone-keyboard";
import { answerAddresses } from "./settings";
import { rectangleOf, scrollOf } from "./support/geometry";
import { columnsThatFit } from "./support/terminal-columns";
import { expect, test, testOnKeptSession } from "./support/test";
import { useWideFont } from "./support/wide-font";
import { colourOf, edgeOf } from "./tagged-sessions";

test.skip(({ isMobile }) => isMobile, "a phone shows one view at every size");

const TABLET = { width: 1133, height: 744 };
const RAIL = 48;
const SETTLED_MS = 1000;

const LONG_WORD = "catalogue-".repeat(12);

async function keepClosed(page: Page, keys: string[]): Promise<void> {
  await page.addInitScript((names) => {
    for (const name of names) localStorage.setItem(name, "closed");
  }, keys);
}

async function widthOf(part: Locator): Promise<number> {
  return (await rectangleOf(part)).width;
}

/** The buttons and fields whose middle or ends a handle would take the press of. The terminal's own
 * field only takes its keys: it is drawn unseen, and nobody presses it. */
function underAHandle(page: Page): Promise<string[]> {
  return page.evaluate(() =>
    [
      ...document.querySelectorAll(
        "button, a, input, textarea:not(.xterm-helper-textarea), summary",
      ),
    ]
      .filter((control) => {
        const { left, right, top, height, width } =
          control.getBoundingClientRect();
        if (!width || !height || !control.checkVisibility()) return false;
        return [left + 1, left + width / 2, right - 1].some((x) =>
          document
            .elementFromPoint(x, top + height / 2)
            ?.closest(".divider, .sessions-handle"),
        );
      })
      .map((control) => control.outerHTML.slice(0, 120)),
  );
}

/** What of a pane's content reaches out of it on either side. */
function cutOff(pane: Locator): Promise<string[]> {
  return pane.evaluate((element) => {
    const { left, right } = element.getBoundingClientRect();
    return [
      ...element.querySelectorAll("button, h1, h2, h3, p, li, [data-item]"),
    ]
      .filter((part) => {
        const shown = part.getBoundingClientRect();
        return (
          shown.width > 0 &&
          (shown.left < left - 0.5 || shown.right > right + 0.5)
        );
      })
      .map((part) => part.outerHTML.slice(0, 120));
  });
}

async function dragByTouch(
  page: Page,
  from: { x: number; y: number },
  distance: number,
): Promise<void> {
  const devtools = await page.context().newCDPSession(page);
  const touch = (type: "touchStart" | "touchMove", x: number) =>
    devtools.send("Input.dispatchTouchEvent", {
      type,
      touchPoints: [{ x, y: from.y }],
    });
  await touch("touchStart", from.x);
  await touch("touchMove", from.x + distance / 2);
  await touch("touchMove", from.x + distance);
  await devtools.send("Input.dispatchTouchEvent", {
    type: "touchEnd",
    touchPoints: [],
  });
  await devtools.detach();
}

/** Has the board list a session that is starting, whose program runs and has not registered. */
async function standInStarting(
  page: Page,
  session: { name: string; directory: string; withoutWindow?: boolean },
): Promise<void> {
  const { name, directory } = session;
  await page.route(/\/api\/board(\?|$)/, async (route) => {
    const response = await route.fetch();
    const board = await response.json();
    board.starting = [session];
    await route.fulfill({ response, json: board });
  });
  await page.route(`**/api/start/${name}`, (route) =>
    route.fulfill({ json: { sid: null, running: true, directory } }),
  );
}

type Rectangle = Awaited<ReturnType<typeof rectangleOf>>;

const middleOf = ({ top, bottom }: Rectangle) => (top + bottom) / 2;

function expectInside(inner: Rectangle, outer: Rectangle, what: string): void {
  const tolerance = 0.5;
  const message = `${what} at ${JSON.stringify(inner)} in ${JSON.stringify(outer)}`;
  expect(inner.left, message).toBeGreaterThanOrEqual(outer.left - tolerance);
  expect(inner.top, message).toBeGreaterThanOrEqual(outer.top - tolerance);
  expect(inner.right, message).toBeLessThanOrEqual(outer.right + tolerance);
  expect(inner.bottom, message).toBeLessThanOrEqual(outer.bottom + tolerance);
}

/** A report that is longer than any sheet is high. */
const LONG_REPORT = {
  "shelf-count": {
    kind: "report",
    title: "The shelves are counted",
    body: "Nothing is missing on this shelf.\n\n".repeat(60),
  },
};

/** Opens the report and expects its sheet as a panel in the middle of the pane, or of the pane's
 * part above `end`, then closes it. */
async function expectSheetInMiddle(page: Page, pane: Locator, end?: number) {
  const panel = await rectangleOf(await openItem(page, "shelf-count"));
  const whole = await rectangleOf(pane);
  const bottom = end ?? whole.bottom;
  const box = { ...whole, bottom, height: bottom - whole.top };
  expect(
    Math.abs(panel.left + panel.right - box.left - box.right) / 2,
    "how far the panel is off the middle across",
  ).toBeLessThanOrEqual(1);
  expect(
    Math.abs(middleOf(panel) - middleOf(box)),
    "how far the panel is off the middle down",
  ).toBeLessThanOrEqual(1);
  expect(panel.width).toBeLessThanOrEqual(640);
  expect(panel.height).toBeLessThanOrEqual(0.92 * box.height + 0.5);
  await closeSheet(page);
  return panel;
}

async function expectSheetInMiddleBesideTerminal(page: Page) {
  const panel = await expectSheetInMiddle(page, page.locator("#main-scroll"));
  expect(panel.right, "the panel's end").toBeLessThanOrEqual(
    (await rectangleOf(page.locator("#control"))).left,
  );
}

/** The heading with the button that closes the pane at the right edge, and below them the buttons that
 * start a session and open the settings, side by side with `spare` px of room beside them. */
async function expectHeadInTwoRows(
  page: Page,
  { spare }: { spare: number },
): Promise<void> {
  const bar = page.locator("#start-bar");
  await expect(bar.locator("#start-open")).toBeVisible();
  const heading = await rectangleOf(bar.locator("h2"));
  const start = await rectangleOf(bar.locator("#start-open"));
  const settings = await rectangleOf(bar.locator("#settings-open"));
  const close = await rectangleOf(bar.locator("#sessions-close"));
  const padding = await bar.evaluate((element) =>
    parseFloat(getComputedStyle(element).paddingRight),
  );
  const edge = (await rectangleOf(bar)).right - padding;

  expect(Math.abs(middleOf(close) - middleOf(heading))).toBeLessThanOrEqual(1);
  expect(close.left).toBeGreaterThanOrEqual(heading.right);
  expect(close.right).toBeCloseTo(edge, 0);
  expect(close.bottom).toBeLessThanOrEqual(start.top);

  expect(Math.abs(middleOf(settings) - middleOf(start))).toBeLessThanOrEqual(1);
  expect(settings.left).toBeGreaterThanOrEqual(start.right);
  expect(edge - settings.right, "the room beside them").toBeGreaterThanOrEqual(
    spare,
  );

  const pane = await rectangleOf(page.locator("#sessions"));
  for (const [what, button] of Object.entries({ start, settings, close }))
    expectInside(button, pane, what);
}

/** Expects the Control view to hold all it shows, the terminal under the bar over it. */
async function expectTerminalInPane(page: Page): Promise<void> {
  const pane = page.locator("#control");
  await expect
    .poll(
      () => pane.evaluate((view) => view.scrollHeight - view.clientHeight),
      { message: "what the pane would have to scroll" },
    )
    .toBeLessThanOrEqual(0);
  const bar = await rectangleOf(page.locator("#control-bar"));
  const frame = await rectangleOf(page.locator("#terminal-frame"));
  expect(frame.top).toBeGreaterThanOrEqual(bar.bottom - 0.5);
  const inputs = await rectangleOf(page.locator(".control-input"));
  expect(inputs.bottom).toBeLessThanOrEqual(
    (await rectangleOf(pane)).bottom + 0.5,
  );
}

/** Opens a starting session beside its terminal and expects "Close", and the keys unless their hint
 * gave way, to stand beside what the bar over the terminal says, all of it whole. Returns the element
 * that says it. */
async function expectControlBarWhole(
  page: Page,
  terminal: { connected(): Promise<void> },
): Promise<Locator> {
  const name = "opening-hours-of-the-reading-room-1";
  await standInStarting(page, {
    name,
    directory: "/home/reader/opening-hours",
  });
  await page.goto(`/#starting:${name}`);
  await terminal.connected();
  const bar = page.locator("#control-bar");
  const state = bar.locator("#control-state");
  const sentence = `${name} has not registered yet; if it asks something, answer it here`;
  await expect(state).toHaveText(sentence);
  await expect(bar.locator("#terminal-close")).toBeVisible();

  const outer = await rectangleOf(bar);
  const middle = middleOf(await rectangleOf(bar.locator("#terminal-close")));
  for (const id of [
    "control-mark",
    "control-state",
    "control-keys",
    "terminal-close",
  ]) {
    const part = bar.locator(`#${id}`);
    if (id === "control-keys" && !(await part.isVisible())) continue;
    const shown = await rectangleOf(part);
    expectInside(shown, outer, id);
    expect(
      Math.abs(middleOf(shown) - middle),
      `how far the middle of ${id} is off the row's`,
    ).toBeLessThanOrEqual(1);
  }
  expect(await widthOf(state)).toBeGreaterThanOrEqual(50);
  const { width, visibleWidth, height, visibleHeight } = await scrollOf(state);
  expect(width).toBeLessThanOrEqual(visibleWidth);
  expect(height).toBeLessThanOrEqual(visibleHeight);
  return state;
}

for (const { width, spare } of [
  { width: 184, spare: -0.5 },
  { width: 236, spare: 16 },
])
  testOnKeptSession(
    `with a mouse the sessions' head has its close button beside the heading in a list of ${width} px, and the others below`,
    async ({ page, keptSession: { sid } }) => {
      await page.addInitScript(
        (stored) => localStorage.setItem("agent-board.sessions", stored),
        String(width),
      );
      await page.goto(`/#${sid}`);
      await expect.poll(() => widthOf(page.locator("#sessions"))).toBe(width);
      await expectHeadInTwoRows(page, { spare });
    },
  );

test.describe("on a tablet", () => {
  test.use({ viewport: TABLET, hasTouch: true });

  testOnKeptSession(
    "the sessions' head has its close button beside the heading and the others in a row below",
    async ({ page, keptSession: { sid } }) => {
      await page.goto(`/#${sid}`);
      await expectHeadInTwoRows(page, { spare: 16 });
    },
  );

  test("the sessions rail shows the selected session's mark, and otherwise stays where it was scrolled", async ({
    page,
    sessions,
  }) => {
    const replies = await BoardReplies.of(page);
    const added = await sessions.addAll(Array.from({ length: 14 }, () => ({})));
    await page.setViewportSize({ width: 932, height: 430 });
    await page.goto(`/#${added[0].sid}`);
    const rail = page.locator("#sessions-rail .rail-sessions");
    const marks = rail.locator(".rail-session");
    await expect(marks).toHaveCount(added.length);
    const { height, visibleHeight } = await scrollOf(rail);
    expect(height).toBeGreaterThan(visibleHeight);
    const sids = await marks.evaluateAll((buttons) =>
      buttons.map(({ id }) => id.replace("rail-tab-", "")),
    );
    const [first, last] = [sids[0], sids.at(-1)!];
    const markOf = (sid: string) => rail.locator(`[id="rail-tab-${sid}"]`);
    const expectSelectedInSight = async (sid: string) => {
      await expect(markOf(sid)).toHaveAttribute("aria-current", "true");
      expectInside(
        await rectangleOf(markOf(sid)),
        await rectangleOf(rail),
        "the selected session's mark",
      );
      for (const around of ["#sessions", ".wrap", "html"])
        expect(
          await scrollOf(page.locator(around)),
          `the scroll of ${around}`,
        ).toMatchObject({ left: 0, top: 0 });
    };

    /* Another fragment alone does not load the page anew. */
    await page.goto(`/#${last}`);
    await page.reload();
    await expectSelectedInSight(last);
    /* It comes after the marks and takes its room from them. */
    await expect(page.locator("#sessions-rail #pause-all-open")).toBeVisible();
    await expectSelectedInSight(last);

    const opener = page.locator("#sessions-open");
    await opener.focus();
    expect((await rectangleOf(markOf(first))).bottom).toBeLessThanOrEqual(
      (await rectangleOf(rail)).top,
    );
    await page.evaluate((address) => {
      location.hash = address;
    }, first);
    await expectSelectedInSight(first);
    await expect(opener).toBeFocused();

    const put = await rail.evaluate((element) => {
      element.scrollTop = 150;
      return element.scrollTop;
    });
    expect((await rectangleOf(markOf(first))).bottom).toBeLessThanOrEqual(
      (await rectangleOf(rail)).top,
    );
    replies.change((reply) =>
      changeSession(reply, first, {
        displayedTitle: "Count the atlases",
        tag: "teal",
      }),
    );
    await expect(markOf(first)).toHaveAttribute("title", /^Count the atlases/);
    expect((await scrollOf(rail)).top).toBe(put);

    await expect(markOf(first)).toHaveAttribute("title", /, tagged teal$/);
    await expect(markOf(first)).toHaveAccessibleName(/, tagged teal$/);
    expect(await edgeOf(markOf(first))).toMatchObject({
      drawn: true,
      colour: await colourOf(page, "teal"),
      width: 3,
    });
    await expect(markOf(last)).not.toHaveAttribute("title", /tagged/);
    expect((await edgeOf(markOf(last))).drawn).toBe(false);
    const tagged = await rectangleOf(markOf(first));
    const untagged = await rectangleOf(markOf(last));
    expect(tagged.width).toBeCloseTo(untagged.width, 1);
    expect(tagged.height).toBeCloseTo(untagged.height, 1);

    const since = new Date().toISOString();
    const withBothSigns = {
      displayedTitle: "Count the atlases",
      items: [
        {
          id: "loan-period",
          kind: "decision",
          title: "How long is a loan?",
          status: "open",
        },
      ],
      pause: {
        state: "paused",
        forced: false,
        words: "Paused",
        askedAt: since,
        pausedAt: since,
      },
      silenced: { since },
    };
    replies.change((reply) => changeSession(reply, first, withBothSigns));
    await expect(markOf(first)).toHaveAccessibleName(/, paused, silenced$/);
    await expect(markOf(first)).toHaveAttribute("title", /, paused, silenced$/);
    const button = await rectangleOf(markOf(first));
    const bell = await rectangleOf(markOf(first).locator(".rail-sign.upper"));
    const bars = await rectangleOf(markOf(first).locator(".rail-sign.lower"));
    expect(bell.bottom).toBeLessThanOrEqual(bars.top);
    for (const sign of [bell, bars]) {
      expect(sign.left).toBeGreaterThan((button.left + button.right) / 2);
      expect(sign.right).toBeLessThanOrEqual((await rectangleOf(rail)).right);
    }
    await expect(markOf(last).locator(".rail-sign")).toHaveCount(0);

    /* A row between two others, each with both signs. */
    const between = sids.slice(0, 3);
    replies.change((reply) => {
      for (const sid of between) changeSession(reply, sid, withBothSigns);
    });
    for (const sid of between)
      await expect(markOf(sid).locator(".rail-sign")).toHaveCount(2);
    const drawn = await marks.evaluateAll((buttons) =>
      buttons.slice(0, 5).map((button) => {
        const boxOf = (element: Element) => {
          const { left, top, right, bottom, width, height } =
            element.getBoundingClientRect();
          return { left, top, right, bottom, width, height };
        };
        return {
          button: boxOf(button),
          mark: boxOf(button.querySelector(":scope > .grouped-mark")!),
          signs: [...button.querySelectorAll(".rail-sign")].map(boxOf),
        };
      }),
    );
    type Box = (typeof drawn)[number]["mark"];
    const distance = (one: Box, other: Box) =>
      Math.hypot(
        (one.left + one.right - other.left - other.right) / 2,
        (one.top + one.bottom - other.top - other.bottom) / 2,
      );
    const signed = drawn.filter(({ signs }) => signs.length > 0);
    expect(signed).toHaveLength(between.length);
    for (const { button, mark, signs } of signed)
      for (const sign of signs) {
        expectInside(sign, button, "a sign");
        expect(sign.left).toBeGreaterThanOrEqual(mark.right);
        for (const other of drawn)
          if (other.mark !== mark)
            expect(distance(sign, mark)).toBeLessThan(
              distance(sign, other.mark) / 2,
            );
      }
  });

  test("three panes fill the window, and a finger beside a handle drags it but on a row opens the row", async ({
    page,
    sessions,
    terminal,
  }) => {
    const { sid } = await sessions.add({
      items: { ...shelves(4), ...LONG_REPORT },
    });
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const overview = page.locator("#main-scroll");
    await expectSheetInMiddleBesideTerminal(page);

    const parts = [
      "#sessions",
      "#sessions-handle",
      "#main-scroll",
      "#divider",
      "#control",
    ];
    let edge = 0;
    for (const part of parts) {
      const shown = await rectangleOf(page.locator(part));
      expect(shown.left, `where ${part} begins`).toBeCloseTo(edge, 0);
      expect(shown.bottom, `where ${part} ends`).toBeCloseTo(TABLET.height, 0);
      edge = shown.right;
    }
    expect(edge).toBeCloseTo(TABLET.width, 0);
    expect(await widthOf(page.locator("#sessions"))).toBe(236);
    expect(await widthOf(overview)).toBe(380);
    await expect(page.locator("#places-bar")).toHaveCount(0);
    await expect(page.locator("#list-foot")).toHaveCount(0);

    const fitting = await columnsThatFit(page);
    expect(fitting).toBeLessThan(80);
    await expect
      .poll(() => terminal.frames("fit").at(-1)?.cols, {
        message: "the columns the session is asked to take",
      })
      .toBe(fitting);
    const control = await rectangleOf(page.locator("#control"));
    const screen = await rectangleOf(
      page.locator("#terminal-frame .xterm-screen"),
    );
    expect(screen.left).toBeGreaterThanOrEqual(control.left);
    expect(screen.right).toBeLessThanOrEqual(control.right);
    expect(await underAHandle(page)).toEqual([]);

    const lastShelf = rowOf(page, "shelf-04");
    const touched = await rectangleOf(lastShelf);
    await page.touchscreen.tap(touched.left + 5, middleOf(touched));
    await expect(openedSheet(page)).toContainText("Label shelf 04");
    await closeSheet(page);
    expect(await widthOf(page.locator("#sessions"))).toBe(236);

    const divider = await rectangleOf(page.locator("#divider"));
    await dragByTouch(page, { x: divider.right + 10, y: 400 }, 60);
    await expect.poll(() => widthOf(overview)).toBeCloseTo(440, 0);
    await page.reload();
    await expect(page.locator("#divider")).toBeVisible();
    await expect.poll(() => widthOf(overview)).toBeCloseTo(440, 0);

    /* Between two groups of rows, as far from the handle as the touch on the row was. */
    const report = rowOf(page, "shelf-count");
    await report.scrollIntoViewIfNeeded();
    const above = await rectangleOf(lastShelf);
    const below = await rectangleOf(report);
    expect(below.top - above.bottom).toBeGreaterThan(10);
    await dragByTouch(
      page,
      { x: above.left + 5, y: (above.bottom + below.top) / 2 },
      -40,
    );
    await expect.poll(() => widthOf(page.locator("#sessions"))).toBe(196);
  });

  test("an open keyboard lowers the panes, and what is typed in stays in sight", async ({
    page,
    sessions,
    terminal,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    const questions = Object.fromEntries(
      Array.from({ length: 8 }, (_, index) => [
        `question-${index + 1}`,
        {
          kind: "decision",
          title: `Where does shelf ${index + 1} go?`,
          order: index + 1,
        },
      ]),
    );
    const { sid } = await sessions.add({
      items: { ...questions, ...shelves() },
    });
    await openControl(page, terminal, sid);
    const overview = page.locator("#main-scroll");
    const message = page.locator(
      '.message-box[data-place="control"] .message-text',
    );
    const keyRow = page.locator("#key-row");
    const size = () => {
      const { cols, rows } = terminal.frames("fit").at(-1)!;
      return { cols: Number(cols), rows: Number(rows) };
    };
    const columns = async () =>
      Promise.all(
        ["#sessions", "#main-scroll", "#control"].map(async (part) => {
          const { left, width } = await rectangleOf(page.locator(part));
          return { part, left, width };
        }),
      );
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
    const whole = size();
    const widths = await columns();

    await rowOf(page, "question-3").tap();
    const answer = openedSheet(page).getByRole("textbox", {
      name: "Your answer",
    });
    await answer.tap();
    await keyboard.leaves({ height: 480, top: 0 });
    await fitted(2);
    expect(await columns()).toEqual(widths);
    expect(size().cols).toBe(whole.cols);
    expect(size().rows).toBeLessThan(whole.rows);
    const field = await rectangleOf(answer);
    const pane = await rectangleOf(overview);
    expect(field.top).toBeGreaterThanOrEqual(pane.top);
    expect(field.bottom).toBeLessThanOrEqual(Math.min(pane.bottom, 480));
    await expect(keyRow).toBeHidden();

    await keyboard.closes();
    await answer.blur();
    await fitted(3);
    expect(size()).toEqual(whole);
    await closeSheet(page);

    const row = rowOf(page, "shelf-10");
    await scrollRowTo(overview, row, 200);
    const { top } = await rectangleOf(row);
    const moved = async () => Math.abs((await rectangleOf(row)).top - top);
    await message.tap();
    await keyboard.leaves({ height: 480, top: 0 });
    await fitted(4);
    await expect(keyRow).toBeVisible();
    expect(await moved()).toBeLessThanOrEqual(1);

    await keyboard.closes();
    await message.blur();
    await fitted(5);
    expect(size()).toEqual(whole);
    expect(await moved()).toBeLessThanOrEqual(1);

    await message.tap();
    await keyboard.leaves({ height: 200, top: 0 });
    await page.clock.runFor(SETTLED_MS);
    for (const bar of [".start-bar", ".head", ".control-bar"])
      await expect(page.locator(bar)).toBeHidden();
    const typed = await rectangleOf(message);
    expect(typed.top).toBeGreaterThanOrEqual(0);
    expect(typed.bottom).toBeLessThanOrEqual(200);
  });

  testOnKeptSession(
    "the session is asked for the columns that fit the pane at the terminal's own text size, and an open keyboard takes rows only",
    async ({ page, keptSession: { sid }, terminal }) => {
      const keyboard = await PhoneKeyboard.of(page);
      await openControl(page, terminal, sid);
      const [whole] = terminal.frames("fit");
      expect(whole.cols).toBe(await columnsThatFit(page));
      expect(whole.cols).toBeLessThan(80);
      await page.clock.runFor(SETTLED_MS);

      await page
        .locator('.message-box[data-place="control"] .message-text')
        .tap();
      await keyboard.leaves({ height: 480, top: 0 });
      await runUntil(
        page,
        "the page asks for the size above the keyboard",
        () => terminal.frames("fit").length > 1,
      );
      await page.clock.runFor(SETTLED_MS);

      const fits = terminal.frames("fit");
      expect(fits).toHaveLength(2);
      expect(fits[1].cols).toBe(whole.cols);
      expect(fits[1].rows).toBeLessThan(whole.rows as number);
      for (const part of ['.message-box[data-place="control"]', "#key-row"]) {
        await expect(page.locator(part)).toBeVisible();
        const shown = await rectangleOf(page.locator(part));
        expect(shown.top, part).toBeGreaterThanOrEqual(0);
        expect(shown.bottom, part).toBeLessThanOrEqual(480);
      }
    },
  );

  test("turning the tablet shows the place chosen beside the terminal, and turning back the three panes", async ({
    page,
    sessions,
    terminal,
  }) => {
    const { sid } = await sessions.add({
      initiative: {
        name: "catalogue-migration",
        phases: [{ title: "Export the records", status: "in_progress" }],
      },
    });
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const initiative = page.locator("#main-initiative");
    const panes = () =>
      Promise.all(
        ["#sessions", "#main-scroll", "#control"].map((part) =>
          rectangleOf(page.locator(part)),
        ),
      );
    await openPlace(page, "initiative");
    const before = await panes();

    await page.setViewportSize({
      width: TABLET.height,
      height: TABLET.width,
    });

    await expect(page.locator(".wrap")).toHaveAttribute(
      "data-arrangement",
      "phone",
    );
    await expect(initiative).toBeVisible();
    await expect(
      page.locator('.message-box[data-place="control"]'),
    ).toBeHidden();

    await page.setViewportSize(TABLET);

    await expect(initiative).toBeVisible();
    await expect(
      page.locator('.message-box[data-place="control"]'),
    ).toBeVisible();
    await expect.poll(panes).toEqual(before);
  });

  test("a phone on its side shows the panes only where its cut-outs leave the Control view 375 pixels", async ({
    page,
    sessions,
    terminal,
  }) => {
    const { sid } = await sessions.add({ items: shelves(4) });
    await page.setViewportSize({ width: 932, height: 430 });
    await page.goto(`/#${sid}`);
    await terminal.connected();
    /* Chromium has no safe areas to emulate; the page reads them again with every resize. */
    await page.evaluate(() => {
      for (const side of ["left", "right"])
        document.documentElement.style.setProperty(`--inset-${side}`, "59px");
      window.dispatchEvent(new Event("resize"));
    });
    const frame = page.locator(".wrap");
    const control = page.locator("#control");

    await expect(frame).toHaveAttribute("data-arrangement", "desk");
    await expect.poll(() => widthOf(control)).toBeGreaterThanOrEqual(375);

    await page.setViewportSize({ width: 929, height: 430 });
    await expect(frame).toHaveAttribute("data-arrangement", "phone");
    await expect(control).toBeHidden();
  });
});

test("a counted session, whose row has no amber square, has it in the rail with its name", async ({
  page,
  sessions,
}) => {
  const [open, counted] = await sessions.addAll([{}, { items: shelves(1) }]);
  await page.goto(`/#${open.sid}`);
  const row = page.locator(`[id="tab-${counted.sid}"]`);
  await expect(row.locator(".grouped-mark")).toHaveClass(/\bidle\b/);

  await page.locator("#sessions-close").click();
  const button = page.locator(`#sessions-rail [id="rail-tab-${counted.sid}"]`);
  await expect(button.locator(":scope > .grouped-mark")).toHaveClass(
    /\bneeds\b/,
  );
  await expect(button).toHaveAccessibleName(/\b1 needs you\b/);
});

test("the sessions and Control close to rails by button and by key, and stay closed", async ({
  page,
  sessions,
  terminal,
}) => {
  const { sid } = await sessions.add({ items: shelves(4) });
  await page.setViewportSize(TABLET);
  await page.goto(`/#${sid}`);
  await terminal.connected();
  const entries = await page.evaluate(() => history.length);
  const overview = page.locator("#main-scroll");
  const rails = {
    sessions: page.locator("#sessions-rail"),
    control: page.locator("#terminal-rail"),
  };
  const press = async (button: string) => {
    await page.locator(button).click();
    expect(
      await page.evaluate(() => document.activeElement !== document.body),
      `a focus after ${button}`,
    ).toBe(true);
  };
  const expectRails = async (sessionsRail: boolean, controlRail: boolean) => {
    await expect(rails.sessions).toBeVisible({ visible: sessionsRail });
    await expect(page.locator("#tabs")).toHaveCount(sessionsRail ? 0 : 1);
    await expect(rails.control).toBeVisible({ visible: controlRail });
    await expect(page.locator("#control")).toBeVisible({
      visible: !controlRail,
    });
  };

  await press("#sessions-close");
  await expectRails(true, false);
  expect(await widthOf(page.locator("#sessions"))).toBe(RAIL);
  await press("#sessions-open");
  await expectRails(false, false);

  const beside = await widthOf(overview);
  await press("#terminal-close");
  await expectRails(false, true);
  expect(await widthOf(rails.control)).toBe(RAIL);
  expect(await widthOf(overview)).toBeGreaterThan(beside);
  const content = await rectangleOf(page.locator("#app"));
  const pane = await rectangleOf(overview);
  const { visibleWidth } = await scrollOf(overview);
  expect(content.width).toBeLessThanOrEqual(760);
  expect(content.left - pane.left).toBeCloseTo(
    pane.left + visibleWidth - content.right,
    0,
  );
  await press("#terminal-open");
  await expectRails(false, false);

  /* The button just pressed left the focus in the Control view, where the keys work too. */
  await page.keyboard.press("]");
  await expectRails(false, true);
  await expect(page.locator("#terminal-open")).toBeFocused();
  await page.keyboard.press("]");
  await expectRails(false, false);
  await expect(page.locator("#terminal-close")).toBeFocused();

  await page.locator("#sessions-close").focus();
  await page.keyboard.press("[");
  await expectRails(true, false);
  await expect(page.locator("#sessions-open")).toBeFocused();
  await page.keyboard.press("]");
  await expectRails(true, true);
  await page.reload();
  await expectRails(true, true);
  expect(await widthOf(overview)).toBe(TABLET.width - 2 * RAIL);
  await page.keyboard.press("[");
  await page.keyboard.press("]");
  await expectRails(false, false);
  expect(await page.evaluate(() => history.length)).toBe(entries);

  await page
    .locator('.message-box[data-place="control"] .message-text')
    .pressSequentially("[]");
  await expect(
    page.locator('.message-box[data-place="control"] .message-text'),
  ).toHaveValue("[]");
  await expectRails(false, false);
  await page.locator("#terminal-frame").click();
  await page.keyboard.type("[]");
  await expect.poll(() => terminal.typed()).toContain("[]");
  await expectRails(false, false);
});

test("an opened row is a panel in the middle of the Overview, and on the window's lower edge where that is as narrow as a phone's", async ({
  page,
  sessions,
  terminal,
}) => {
  const { sid } = await sessions.add({ items: LONG_REPORT });
  await page.setViewportSize(TABLET);
  await page.goto(`/#${sid}`);
  await terminal.connected();
  await expectSheetInMiddleBesideTerminal(page);

  const overview = page.locator("#main-scroll");
  const beside = await widthOf(overview);
  await page.locator("#terminal-close").click();
  await expect.poll(() => widthOf(overview)).toBeGreaterThan(beside);
  await expectSheetInMiddle(page, overview);

  const pane = page.locator("#page-pane");
  await page.setViewportSize({ width: 800, height: 900 });
  await openPlace(page, "items");
  const places = await rectangleOf(page.locator("#places-bar"));
  await expectSheetInMiddle(page, pane, places.top - 8);
  const dimmedTo = await (
    await openItem(page, "shelf-count")
  ).evaluate((sheet) => {
    const { backgroundPositionY, backgroundSize } = getComputedStyle(
      sheet,
      "::backdrop",
    );
    return (
      parseFloat(backgroundPositionY) + parseFloat(backgroundSize.split(" ")[1])
    );
  });
  expect(dimmedTo, "the end of the dimming, below the bar").toBeCloseTo(900, 0);
  await closeSheet(page);

  await page.setViewportSize({ width: 375, height: 667 });
  const panel = await rectangleOf(await openItem(page, "shelf-count"));
  expect(panel.left, "the panel's left side").toBeCloseTo(0, 0);
  expect(panel.right, "the panel's right side").toBeCloseTo(375, 0);
  expect(panel.bottom, "the panel's lower edge").toBeCloseTo(667, 0);
  expect(panel.height).toBeLessThanOrEqual(0.92 * 667 + 0.5);
});

for (const [name, closed] of [
  ["Control", ["agent-board.terminal"]],
  ["the sessions", ["agent-board.sessions-pane"]],
  [
    "the sessions and Control",
    ["agent-board.terminal", "agent-board.sessions-pane"],
  ],
] as const) {
  testOnKeptSession(
    `with ${name} closed, the session can be ended from its menu`,
    async ({ page, keptSession: { sid } }) => {
      await page.setViewportSize(TABLET);
      await keepClosed(page, [...closed]);
      await page.goto(`/#${sid}`);
      await openSessionMenu(page);
      const end = page.locator("#end-session");
      await expect(end).toBeInViewport({ ratio: 1 });

      await end.click();

      await expect(page.locator("#end-confirm")).toBeInViewport({ ratio: 1 });
      await page.locator("#end-cancel").click();
    },
  );
}

testOnKeptSession(
  "with the sessions closed, the board's warnings are one line over the Overview",
  async ({ page, keptSession: { sid } }) => {
    await answerAddresses(page, { wildcardConfigured: true });
    await page.setViewportSize(TABLET);
    await keepClosed(page, ["agent-board.sessions-pane"]);
    await page.goto(`/#${sid}`);
    const folded = page.locator("#main-scroll #board-warnings.folded");
    const line = folded.locator(".warnings-line");
    await expect(line).toBeInViewport({ ratio: 1 });

    await line.click();

    await expect(line).toHaveAttribute("aria-expanded", "true");
    await expect(folded).toContainText("The board listens on every network");

    await page.locator("#sessions-open").click();

    await expect(page.locator("#sessions #board-warnings")).toContainText(
      "The board listens on every network",
    );
    await expect(page.locator("#board-warnings.folded")).toHaveCount(0);
  },
);

test.describe("at 900 px", () => {
  test.use({ viewport: { width: 900, height: 700 }, hasTouch: true });

  testOnKeptSession(
    "the head of the opened sessions has its close button beside the heading and the others in a row below",
    async ({ page, keptSession: { sid } }) => {
      await page.goto(`/#${sid}`);
      await page.locator("#sessions-open").click();
      await expectHeadInTwoRows(page, { spare: 16 });
    },
  );

  test("the bar over a starting session's terminal wraps a long sentence", async ({
    page,
    terminal,
  }) => {
    const state = await expectControlBarWhole(page, terminal);
    expect(
      await state.evaluate((said) => {
        const range = document.createRange();
        range.selectNodeContents(said);
        return range.getClientRects().length;
      }),
      "the lines of the sentence",
    ).toBeGreaterThan(1);
    await expectTerminalInPane(page);
  });

  test("one of the outer panes is a rail at a time, and nothing in the Overview is cut", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({
      items: {
        "shelf-labels": {
          kind: "action",
          title: `Label the shelves of ${LONG_WORD}`,
          why: `The labels are listed in ${LONG_WORD}.`,
        },
        "loan-period": {
          kind: "decision",
          title: "How long is a loan of a book that another library owns?",
          options: [
            { label: "Three weeks, as for the books of this library" },
            { label: "Whatever the owning library allows" },
          ],
        },
      },
      initiative: {
        name: LONG_WORD,
        phases: [
          {
            title: `Export the records of ${LONG_WORD}`,
            status: "in_progress",
            description: `The files are named ${LONG_WORD}.`,
          },
        ],
      },
    });
    const sessionsRail = page.locator("#sessions-rail");
    const controlRail = page.locator("#terminal-rail");
    const overview = page.locator("#main-scroll");
    await page.goto(`/#${sid}`);
    await expect(sessionsRail).toBeVisible();
    await expect(controlRail).toBeHidden();

    await page.locator("#sessions-open").click();
    await expect(controlRail).toBeVisible();
    await expect(sessionsRail).toBeHidden();

    await page.locator("#terminal-open").click();
    await expect(sessionsRail).toBeVisible();
    await expect(controlRail).toBeHidden();

    expect(await widthOf(overview)).toBe(380);
    for (const place of ["items", "initiative"] as const) {
      await openPlace(page, place);
      const { width, visibleWidth } = await scrollOf(overview);
      expect(width, `the width of ${place}`).toBeLessThanOrEqual(visibleWidth);
      expect(await cutOff(overview), `cut off in ${place}`).toEqual([]);
    }
  });
});

for (const hasTouch of [false, true]) {
  test.describe(`below 900 px, ${hasTouch ? "by touch" : "with a mouse"}`, () => {
    test.use({ viewport: { width: 880, height: 700 }, hasTouch });

    test("one view shows at a time, its places at the bottom count what waits", async ({
      page,
      sessions,
    }) => {
      const { sid } = await sessions.add({
        items: {
          "shelf-labels": {
            kind: "action",
            title: "Label the shelves",
            why: "The new labels are printed.",
          },
          "loan-period": { kind: "decision", title: "How long is a loan?" },
          "shelf-count": {
            kind: "report",
            title: "The shelves are counted",
            body: "Nothing is missing.",
          },
        },
      });
      await page.goto(`/#${sid}`);
      await expect(page.locator(".wrap")).toHaveAttribute(
        "data-arrangement",
        "phone",
      );
      expect((await rectangleOf(page.locator("#places-bar"))).bottom).toBe(
        700 - 12,
      );
      const counted = page
        .locator("#places-bar")
        .getByLabel("3 in all: 2 need you, 1 to read");
      const items = page.locator("#main-items");
      const message = page.locator('.message-box[data-place="control"]');
      await expect(counted).toHaveText("3");
      await expect(counted).toHaveAttribute("title", "Needs you · 1 to read");
      await expect(items).toBeVisible();
      await expect(message).toBeHidden();

      await openPlace(page, "control");
      await expect(counted).toHaveText("3");
      await expect(message).toBeVisible();
      await expect(items).toBeHidden();

      await openPlace(page, "items");
      await expect(items).toBeVisible();
      await expect(message).toBeHidden();
    });
  });
}

testOnKeptSession(
  "a session without a terminal has the whole width for its Overview, which says why",
  async ({ page, keptSession: { sid } }) => {
    const replies = await BoardReplies.of(page);
    replies.change((reply) =>
      changeSession(reply, sid, { controllable: false }),
    );
    await page.setViewportSize(TABLET);
    await page.goto(`/#${sid}`);

    const why = page.locator("#session .no-terminal");
    await expect(why).toContainText("has not reported its terminal");
    await expect(why).toBeInViewport({ ratio: 1 });
    const title = await rectangleOf(page.locator("#session h1"));
    expect((await rectangleOf(why)).top).toBeGreaterThanOrEqual(title.bottom);
    for (const part of ["#control", "#terminal-rail", "#divider"])
      await expect(page.locator(part)).toBeHidden();
    expect((await rectangleOf(page.locator("#main-scroll"))).right).toBe(
      TABLET.width,
    );
  },
);

test("at the desk the bar over a starting session's terminal keeps its sentence whole", async ({
  page,
  terminal,
}) => {
  await page.setViewportSize({ width: 1400, height: 900 });
  await expectControlBarWhole(page, terminal);

  const keys = page.locator("#control-keys");
  await expect(keys).toHaveText(/back to Overview|or click to type here/);
  expect(await widthOf(keys.locator("> span"))).toBeLessThanOrEqual(1);
});

/** Expects the bar over a connected terminal to be one row: the state and "Close" whole, and the
 * hint, however much of it fits, with all its words and inside the pane. */
async function expectBarInOneRow(page: Page, hint: string): Promise<void> {
  const bar = page.locator("#control-bar");
  const state = bar.locator("#control-state");
  const close = bar.locator("#terminal-close");
  const keys = bar.locator("#control-keys");
  await expect(keys).toHaveText(hint);
  await expect(state).toHaveText("Connected");
  expect((await rectangleOf(bar)).height).toBe(51);

  for (const part of [state, close]) {
    const { width, visibleWidth, height, visibleHeight } = await scrollOf(part);
    expect(width).toBeLessThanOrEqual(visibleWidth);
    expect(height).toBeLessThanOrEqual(visibleHeight);
  }

  const pane = await rectangleOf(page.locator("#control"));
  expectInside(await rectangleOf(close), pane, "terminal-close");
  const hintBox = await rectangleOf(keys);
  expectInside(hintBox, pane, "control-keys");
  expect(hintBox.width).toBeGreaterThan(0);
}

/** `expectBarInOneRow` with the hint of a focused terminal and with that of one left by its chord. */
async function expectOneRowWithEitherHint(page: Page): Promise<void> {
  await page.locator("#terminal-frame").click();
  await expectBarInOneRow(page, "Alt ` back to Overview");
  await page.keyboard.press("Alt+Backquote");
  await expectBarInOneRow(page, "i or click to type here");
}

testOnKeptSession(
  "over a terminal of 375 px the bar stays one row in any font, and the hint is what gives way",
  async ({ page, keptSession: { sid }, terminal }) => {
    await page.setViewportSize({ width: 1400, height: 900 });
    await page.goto(`/#${sid}`);
    await terminal.connected();
    await page.locator("#divider").press("End");
    await expect.poll(() => widthOf(page.locator("#control"))).toBeCloseTo(375);

    await expectOneRowWithEitherHint(page);

    await useWideFont(page);
    await expectOneRowWithEitherHint(page);
    await expectTerminalInPane(page);
  },
);

test("the terminal takes its room again when the bar over it grows and shrinks", async ({
  page,
  terminal,
}) => {
  await page.setViewportSize({ width: 1400, height: 900 });
  const session = {
    name: "opening-hours-of-the-reading-room-1",
    directory: "/home/reader/opening-hours",
    withoutWindow: false,
  };
  await standInStarting(page, session);
  await page.goto(`/#starting:${session.name}`);
  await terminal.connected();

  const bar = page.locator("#control-bar");
  const line = page.locator("#starting-attach");
  const rows = () => terminal.frames("fit").at(-1)?.rows as number | undefined;
  await expect(page.locator("#control-state")).toContainText(
    "has not registered yet",
  );
  await expect.poll(rows).toBeDefined();
  await expectTerminalInPane(page);
  const before = rows()!;
  const { height } = await rectangleOf(bar);

  /* Longer than the pause between two reads of the board. */
  const read = { timeout: 15_000 };
  session.withoutWindow = true;
  await expect(line).toBeVisible(read);
  expect((await rectangleOf(bar)).height).toBeGreaterThan(height);
  await expect.poll(rows).toBeLessThan(before);
  await expectTerminalInPane(page);

  session.withoutWindow = false;
  await expect(line).toHaveCount(0, read);
  await expect.poll(rows).toBe(before);
  await expectTerminalInPane(page);
});

test("a starting session stands beside its terminal, and can be ended from its header", async ({
  page,
  terminal,
}) => {
  const name = "opening-hours-1";
  await standInStarting(page, {
    name,
    directory: "/home/reader/opening-hours",
  });
  const asked: string[] = [];
  await page.route(`**/api/start/${name}/ending`, (route) => {
    asked.push(route.request().method());
    return route.fulfill({ json: {} });
  });
  await page.setViewportSize(TABLET);
  await page.goto(`/#starting:${name}`);
  await terminal.connected();

  const header = page.locator("#session");
  const sentence = page.getByText("This session is starting.");
  await expect(header.locator("#control-menu")).toBeVisible();
  await expect(sentence).toBeInViewport({ ratio: 1 });
  const head = await rectangleOf(header);
  expect((await rectangleOf(sentence)).top).toBeGreaterThanOrEqual(head.bottom);
  expect(head.right).toBeLessThanOrEqual(
    (await rectangleOf(page.locator("#control"))).left,
  );

  await openSessionMenu(page);
  await page.locator("#end-session").click();
  await page.locator("#end-confirm").click();

  await expect.poll(() => asked).toEqual(["POST"]);
});
