import type { Page } from "@playwright/test";

import { openControl, resizeWindow, runUntil } from "./control-view";
import { rectangleOf } from "./support/geometry";
import type { ScriptedTerminal } from "./support/scripted-terminal";
import { type SharedPage, SharedSession } from "./support/shared-session";
import {
  columnsThatFit,
  drawnTerminal,
  terminalMeasures,
} from "./support/terminal-columns";
import { expect, test, testOnKeptSession } from "./support/test";

/* Past every settle time of the page. */
const SETTLED_MS = 1500;
/* The page gives up a connection that is silent for longer. */
const ALIVE_EVERY_MS = 2000;

function fitsReach(page: Page, terminal: ScriptedTerminal, count: number) {
  return runUntil(
    page,
    `the page asks for a size, ${count} times in all`,
    () => terminal.frames("fit").length >= count,
  );
}

testOnKeptSession(
  "the page takes the terminal's size, leaves it to another viewer, and takes it back on use",
  async ({ page, keptSession: { sid }, terminal }) => {
    await openControl(page, terminal, sid);
    const frame = page.locator("#terminal-frame");
    const rows = frame.locator(".xterm-rows > div");
    await runUntil(
      page,
      "the terminal has the size asked for",
      async () => (await rows.count()) === terminal.frames("fit")[0].rows,
    );

    await test.step("another viewer's size is shown whole and not disputed", async () => {
      terminal.tell({ type: "size", cols: 200, rows: 20 });
      terminal.tell({ type: "responder", responder: false });
      await runUntil(
        page,
        "the terminal has the other viewer's size",
        async () => (await rows.count()) === 20,
      );
      await resizeWindow(page, -100);
      await page.clock.runFor(SETTLED_MS);
      expect(terminal.frames("fit")).toHaveLength(1);
      const { width } = await rectangleOf(frame);
      const screen = await rectangleOf(frame.locator(".xterm-screen"));
      expect(screen.width).toBeLessThanOrEqual(width + 1);
    });

    await test.step("a click in the terminal takes the size back, by one request", async () => {
      await frame.click();
      await fitsReach(page, terminal, 2);
      terminal.tell({ type: "responder", responder: true });
      await page.clock.runFor(SETTLED_MS);
      expect(terminal.frames("fit")).toHaveLength(2);
      await expect(rows).toHaveCount(terminal.frames("fit")[1].rows as number);
    });
  },
);

testOnKeptSession(
  "a window keeps the size however long it is left, and asks for nothing when it is used again",
  async ({ page, keptSession: { sid }, terminal }) => {
    await openControl(page, terminal, sid);
    const window = (type: "blur" | "focus") =>
      page.evaluate((name) => self.dispatchEvent(new Event(name)), type);

    terminal.tell({ type: "responder", responder: true });
    for (const leftForMs of [999, 60_000]) {
      await window("blur");
      for (let left = leftForMs; left > 0; left -= ALIVE_EVERY_MS) {
        terminal.tell({ type: "alive" });
        await page.clock.runFor(Math.min(left, ALIVE_EVERY_MS));
      }
      await window("focus");
      await page.clock.runFor(SETTLED_MS);
      expect(terminal.frames("release")).toHaveLength(0);
      expect(terminal.frames("fit")).toHaveLength(1);
    }
  },
);

testOnKeptSession(
  "a window resized in several steps asks for one new size",
  async ({ page, keptSession: { sid }, terminal }) => {
    await openControl(page, terminal, sid);
    for (const by of [-40, -40, -40]) {
      await resizeWindow(page, by);
      await page.clock.runFor(100);
    }
    await fitsReach(page, terminal, 2);
    await page.clock.runFor(SETTLED_MS);
    const fits = terminal.frames("fit");
    expect(fits).toHaveLength(2);
    expect(fits[1].rows).toBeLessThan(fits[0].rows as number);
  },
);

testOnKeptSession(
  "an adjustment of the divider asks for one new size when it is over",
  async ({ page, isMobile, keptSession: { sid }, terminal }) => {
    test.skip(isMobile, "a phone shows one view at a time and has no divider");
    await openControl(page, terminal, sid);
    const divider = page.locator("#divider");
    const { left, top, width, height } = await rectangleOf(divider);
    const x = left + width / 2;
    const y = top + height / 2;
    const [before] = terminal.frames("fit");

    await test.step("dragged by the mouse", async () => {
      await page.mouse.move(x, y);
      await page.mouse.down();
      for (const by of [20, 40, 60]) {
        await page.mouse.move(x - by, y);
        await page.clock.runFor(SETTLED_MS);
      }
      expect((await rectangleOf(divider)).left).toBeCloseTo(left - 60, 0);
      expect(terminal.frames("fit")).toHaveLength(1);
      await page.mouse.up();
      await fitsReach(page, terminal, 2);
      await page.clock.runFor(SETTLED_MS);
      const fits = terminal.frames("fit");
      expect(fits).toHaveLength(2);
      expect(fits[1].cols).toBeGreaterThan(before.cols as number);
    });

    await test.step("moved by several keys", async () => {
      await divider.focus();
      for (let press = 0; press < 4; press += 1) {
        await page.keyboard.press("ArrowRight");
        await page.clock.runFor(100);
      }
      expect(terminal.frames("fit")).toHaveLength(2);
      await fitsReach(page, terminal, 3);
      await page.clock.runFor(SETTLED_MS);
      expect(terminal.frames("fit")).toHaveLength(3);
    });

    const stored = await page.evaluate(() =>
      localStorage.getItem("agent-board.split"),
    );
    expect(Number(stored)).toBeGreaterThan(0);
    expect(Number(stored)).toBeLessThan(1);
  },
);

const DESK = { viewport: { width: 1400, height: 900 } };
const PAIRS = [
  {
    pair: "a phone and a desk",
    small: {
      viewport: { width: 390, height: 844 },
      deviceScaleFactor: 2,
      hasTouch: true,
      isMobile: true,
    },
  },
  {
    pair: "a tablet and a desk",
    small: { viewport: { width: 820, height: 1180 }, hasTouch: true },
  },
];

/** Gives the page the focus or takes it, as another window of its computer does. */
function setFocus({ page }: SharedPage, has: boolean) {
  return page.evaluate(
    (name) => self.dispatchEvent(new Event(name)),
    has ? "focus" : "blur",
  );
}

/** Shows the page's tab or hides it, and gives it the focus or takes it with that. */
function showTab({ page }: SharedPage, shown: boolean) {
  return page.evaluate((isShown) => {
    Object.defineProperties(document, {
      hidden: { configurable: true, get: () => !isShown },
      visibilityState: {
        configurable: true,
        get: () => (isShown ? "visible" : "hidden"),
      },
    });
    document.dispatchEvent(new Event("visibilitychange"));
    self.dispatchEvent(new Event(isShown ? "focus" : "blur"));
  }, shown);
}

/**
 * Does `act` while the session host reads nothing, until both pages have asked for something. It
 * then reads what the pages asked for in the order of `asking`.
 */
async function crossing(
  session: SharedSession,
  asking: [SharedPage, SharedPage],
  act: () => Promise<void>,
) {
  const before = asking.map((one) => one.requests().length);
  session.holdRequests();
  await act();
  await session.until("both pages ask for something", () =>
    asking.every((one, index) => one.requests().length > before[index]),
  );
  session.readRequests(asking);
}

/** Every page has its latest request answered, is told that `owner` has the size, and shows it. */
async function expectOwner(session: SharedSession, owner: SharedPage) {
  const rows = ({ page }: SharedPage) =>
    page.locator("#terminal-frame .xterm-rows > div");
  const isTold = (one: SharedPage) =>
    one.facts.at(-1)?.owner === (one === owner ? "you" : "page");
  await session.until("every page is told the owner", () =>
    session.pages.every(isTold),
  );
  await session.pass(SETTLED_MS);
  const { generation } = owner.facts.at(-1)!;
  const { cols, rows: ownRows } = owner.requests().at(-1)!;
  expect(session.size).toEqual({ cols, rows: ownRows });
  for (const one of session.pages) {
    expect(one.facts.at(-1)).toMatchObject({
      generation,
      owner: one === owner ? "you" : "page",
      size: session.size,
    });
    expect(one.requests().at(-1)).toMatchObject({
      type: "wantSize",
      seq: one.facts.at(-1)!.answered,
    });
    await expect(rows(one)).toHaveCount(session.size.rows);
  }
}

/**
 * A page asks for nothing when it is tapped while it knows that it has the size of its room, and
 * for the size when it knows that another one has it.
 */
async function expectTapsToAgree(
  session: SharedSession,
  owner: SharedPage,
  other: SharedPage,
) {
  const tap = async ({ page }: SharedPage) => {
    await page.locator("#terminal-frame").click();
    await session.pass(SETTLED_MS);
  };
  const before = owner.requests().length;
  await tap(owner);
  expect(owner.requests()).toHaveLength(before);
  await tap(other);
  await expectOwner(session, other);
}

testOnKeptSession(
  "a page that does not own the size shows the columns of a narrow pane, within its own room and not scaled up",
  async ({ isMobile, openPage, keptSession: { sid } }) => {
    test.skip(isMobile, "runs in the desk project only");
    const session = new SharedSession();
    const wide = await session.open(await openPage(DESK), sid);
    const narrowPage = await openPage(DESK);
    /* A split past every limit: the pane has its least width. */
    await narrowPage.addInitScript(() =>
      localStorage.setItem("agent-board.split", "0.9999"),
    );
    const narrow = await session.open(narrowPage, sid);
    await expectOwner(session, narrow);

    const { cols, rows } = session.size;
    expect(cols).toBe(await columnsThatFit(narrow.page));
    expect(cols).toBeLessThan(80);
    await expect(
      wide.page.locator("#terminal-frame .xterm-rows > div"),
    ).toHaveCount(rows);
    const { cell } = await terminalMeasures(wide.page);
    const { own, shown, past } = await drawnTerminal(wide.page);
    expect(Math.round(own / cell)).toBe(cols);
    expect(shown).toBeLessThanOrEqual(own + 0.5);
    expect(past).toBeLessThanOrEqual(0.5);
  },
);

for (const { pair, small } of PAIRS) {
  test.describe(`${pair} on one session`, () => {
    /* The windows are set here, so one project is enough. */
    test.skip(({ isMobile }) => isMobile, "runs in the desk project only");

    let session: SharedSession;
    let touch: SharedPage;
    let desk: SharedPage;

    testOnKeptSession.beforeEach(async ({ openPage, keptSession: { sid } }) => {
      session = new SharedSession();
      touch = await session.open(await openPage(small), sid);
      desk = await session.open(await openPage(DESK), sid);
      await expectOwner(session, desk);
    });

    testOnKeptSession(
      "agree on the size when the windows of both change at the same moment",
      async () => {
        const { rows } = session.size;
        await crossing(session, [touch, desk], async () => {
          await resizeWindow(touch.page, -200);
          await resizeWindow(desk.page, -200);
        });

        await expectOwner(session, desk);
        expect(session.size.rows).toBeLessThan(rows);
        await expectTapsToAgree(session, desk, touch);
      },
    );

    testOnKeptSession(
      "agree on the size when one is typed in while the other is resized",
      async () => {
        await crossing(session, [desk, touch], async () => {
          await resizeWindow(desk.page, -200);
          await touch.page.locator("#terminal-frame textarea").focus();
          await touch.page.keyboard.press("x");
        });
        await expectOwner(session, touch);

        await crossing(session, [touch, desk], async () => {
          await resizeWindow(touch.page, -200);
          await desk.page.locator("#terminal-frame textarea").focus();
          await desk.page.keyboard.press("y");
        });
        await expectOwner(session, desk);

        /* The other order: the page that owned the size when it asked is the last to be heard. */
        await crossing(session, [touch, desk], async () => {
          await resizeWindow(desk.page, 100);
          await touch.page.locator("#terminal-frame textarea").focus();
          await touch.page.keyboard.press("z");
        });
        await expectOwner(session, desk);
        expect([touch.typed(), desk.typed()]).toEqual(["xz", "y"]);
        await expectTapsToAgree(session, desk, touch);
      },
    );

    testOnKeptSession(
      "agree on the size when the focus goes from one to the other",
      async () => {
        await setFocus(touch, false);
        await session.pass(SETTLED_MS);
        await expectOwner(session, desk);

        const before = desk.requests().length;
        await setFocus(desk, false);
        await session.pass(SETTLED_MS);
        expect(desk.requests()).toHaveLength(before);
        await expectOwner(session, desk);

        await crossing(session, [desk, touch], async () => {
          await resizeWindow(desk.page, -200);
          await setFocus(touch, true);
        });
        await expectOwner(session, touch);
        await expectTapsToAgree(session, touch, desk);
      },
    );

    testOnKeptSession(
      "agree on the size when the tab of one is hidden and shown again",
      async () => {
        const { rows } = session.size;
        const before = desk.requests().length;
        await showTab(desk, false);
        await resizeWindow(desk.page, -200);
        await session.pass(SETTLED_MS);
        expect(desk.requests()).toHaveLength(before);
        await expectOwner(session, desk);

        await crossing(session, [touch, desk], async () => {
          await resizeWindow(touch.page, -200);
          await showTab(desk, true);
        });
        await expectOwner(session, desk);
        expect(session.size.rows).toBeLessThan(rows);
        await expectTapsToAgree(session, desk, touch);
      },
    );
  });
}
