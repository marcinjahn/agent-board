import type { Locator, Page } from "@playwright/test";

import { answerControls, BoardReplies, changeSession } from "./board-replies";
import { openControl } from "./control-view";
import {
  backToList,
  closeSessionMenu,
  menuButton,
  openPlace,
  openSessionMenu,
  sessionMenu,
} from "./navigation";
import { hold, listsScroller, rowOf, shelves } from "./overview";
import { standInForClipboard } from "./support/clipboard";
import { rectangleOf, scrollOf } from "./support/geometry";
import { suiteFont } from "./support/suite-font";
import { expect, test, TestSessions } from "./support/test";
import { useWideFont } from "./support/wide-font";
import { colourOf, edgeOf, TAG_ROUTE } from "./tagged-sessions";

const STARTING = "opening-hours-1";

const anyEnd = (page: Page) =>
  page.locator("button", { hasText: "End session" });

const idEntry = (page: Page) => sessionMenu(page).locator("#copy-session-id");

const idText = (page: Page) => sessionMenu(page).locator(".menu-session-id");

const tagChoices = (page: Page) => sessionMenu(page).getByRole("radio");

const tagChoice = (page: Page, name: string) =>
  sessionMenu(page).getByRole("radio", { name, exact: true });

/** The end of the session is nowhere while the menu is closed, and only in the menu while it is open. */
async function expectEndInMenuAlone(page: Page) {
  await expect(anyEnd(page)).toHaveCount(0);
  await openSessionMenu(page);
  await expect(sessionMenu(page).locator("#end-session")).toBeVisible();
  await expect(anyEnd(page)).toHaveCount(1);
  await closeSessionMenu(page);
  await expect(anyEnd(page)).toHaveCount(0);
}

test("in each place of a phone's session, End session is in the menu alone", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(!isMobile, "only a phone shows one place at a time");
  const { sid } = await sessions.add({
    items: shelves(),
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Export the records", status: "in_progress" }],
    },
  });
  await openControl(page, terminal, sid);
  await expectEndInMenuAlone(page);
  await openPlace(page, "items");
  await expectEndInMenuAlone(page);
  await openPlace(page, "initiative");
  await expectEndInMenuAlone(page);
});

test("on a desk with the terminal closed, End session is in the menu alone", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(isMobile, "only a desk has a terminal to close");
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  await page.locator("#terminal-close").click();
  await expect(page.locator("#terminal-open")).toBeVisible();
  await expectEndInMenuAlone(page);
});

test("for a session that is starting, End session is in the menu alone", async ({
  page,
  terminal,
}) => {
  const directory = "/home/reader/opening-hours";
  await page.route(/\/api\/board(\?|$)/, async (route) => {
    const response = await route.fetch();
    const board = await response.json();
    board.starting = [{ name: STARTING, directory }];
    await route.fulfill({ response, json: board });
  });
  await page.route(`**/api/start/${STARTING}`, (route) =>
    route.fulfill({ json: { sid: null, running: true, directory } }),
  );
  await page.goto(`/#starting:${STARTING}`);
  await terminal.connected();
  await expectEndInMenuAlone(page);

  await openSessionMenu(page);
  await expect(sessionMenu(page).locator("#end-session")).toBeVisible();
  await expect(tagChoices(page)).toHaveCount(0);
  await expect(idEntry(page)).toHaveCount(0);
  await expect(idText(page)).toHaveCount(0);
});

test(
  "the menu of a session that is not live holds its tag and Archive session, and no end is anywhere",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const replies = await BoardReplies.of(page);
    const { sid } = await sessions.add();
    replies.change((reply) =>
      changeSession(reply, sid, { live: false, controllable: false }),
    );
    await page.goto(`/#${sid}`);
    await expect(page.locator("#archive")).toHaveCount(0);
    await openSessionMenu(page);
    await expect(tagChoice(page, "None")).toBeFocused();
    await expect(tagChoices(page)).toHaveCount(6);
    await expect(sessionMenu(page).locator("#archive")).toBeVisible();
    await expect(sessionMenu(page).locator(".menu-state")).toHaveCount(0);
    await expect(anyEnd(page)).toHaveCount(0);
  },
);

/** The bodies of the requests that set a tag, in the order they are sent from now on. */
function tagsSent(page: Page): unknown[] {
  const bodies: unknown[] = [];
  page.on("request", (request) => {
    if (TAG_ROUTE.test(request.url())) bodies.push(request.postDataJSON());
  });
  return bodies;
}

/** Expects one choice alone to be marked as the session's tag. */
async function expectChosen(page: Page, name: string): Promise<void> {
  await expect(tagChoice(page, name)).toHaveAttribute("aria-checked", "true");
  await expect(
    sessionMenu(page).locator('[role="radio"][aria-checked="true"]'),
  ).toHaveCount(1);
  await expect(tagChoice(page, name).locator(".tag-check .icon")).toBeVisible();
  await expect(sessionMenu(page).locator(".tag-check .icon")).toHaveCount(1);
}

/** The tag where the session is named: in the phone's bar, or in the header. */
const namedTag = (page: Page, isMobile: boolean) =>
  page.locator(
    isMobile ? "#phone-bar .tag-square" : "#session h1 .session-tag",
  );

const rowOfSession = (page: Page, sid: string) =>
  page.locator(`[id="tab-${sid}"]`);

test("a tag chosen in the menu is on the row and beside the name at once, and None takes it away", async ({
  page,
  isMobile,
  sessions,
}) => {
  const { sid } = await sessions.add();
  const sent = tagsSent(page);
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  await expect(sessionMenu(page).getByRole("radiogroup")).toHaveAccessibleName(
    "Tag",
  );
  await expect(tagChoices(page)).toHaveText([
    "None",
    "Sky",
    "Teal",
    "Lime",
    "Pink",
    "Purple",
  ]);
  await expectChosen(page, "None");
  await expect(namedTag(page, isMobile)).toHaveCount(0);
  if (isMobile)
    for (const choice of await tagChoices(page).all())
      expect(
        (await rectangleOf(choice)).height,
        "a choice's height",
      ).toBeGreaterThanOrEqual(44);

  /* What these keys send would come before the first press. */
  for (const [key, name] of [
    ["ArrowRight", "Sky"],
    ["ArrowDown", "Teal"],
    ["ArrowLeft", "Sky"],
    ["ArrowUp", "None"],
    ["ArrowLeft", "Purple"],
  ]) {
    await page.keyboard.press(key);
    await expect(tagChoice(page, name)).toBeFocused();
  }
  await expectChosen(page, "None");

  await tagChoice(page, "Teal").click();
  await expect(namedTag(page, isMobile)).toHaveAccessibleName("tagged teal");
  await expectChosen(page, "Teal");
  await expect(tagChoice(page, "Teal")).toBeFocused();
  await expect(sessionMenu(page)).toBeVisible();
  await expect.poll(() => sent).toEqual([{ tag: "teal" }]);

  const row = rowOfSession(page, sid);
  if (isMobile) {
    await closeSessionMenu(page);
    await backToList(page);
  }
  await expect(row).toHaveAttribute("title", /, tagged teal$/);
  expect((await edgeOf(row)).colour).toBe(await colourOf(page, "teal"));
  if (isMobile) {
    await row.click();
    await openSessionMenu(page);
    await expect(tagChoice(page, "Teal")).toBeFocused();
  }

  await tagChoice(page, "None").click();
  await expect(namedTag(page, isMobile)).toHaveCount(0);
  await expectChosen(page, "None");
  await expect(tagChoice(page, "None")).toBeFocused();
  await expect.poll(() => sent).toEqual([{ tag: "teal" }, { tag: null }]);
  if (isMobile) {
    await closeSessionMenu(page);
    await backToList(page);
  }
  await expect(row).not.toHaveAttribute("title", /tagged/);
  expect((await edgeOf(row)).drawn).toBe(false);
});

test("of tags chosen while one is being written, the last is the session's", async ({
  page,
  isMobile,
  sessions,
}) => {
  const { sid } = await sessions.add();
  const release = await hold(page, TAG_ROUTE);
  const sent = tagsSent(page);
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  await tagChoice(page, "Sky").click();
  await expect.poll(() => sent).toEqual([{ tag: "sky" }]);
  await tagChoice(page, "Lime").click();
  await tagChoice(page, "Pink").click();
  await expectChosen(page, "Pink");

  const written = page.waitForResponse(
    (response) =>
      TAG_ROUTE.test(response.url()) &&
      response.request().postDataJSON().tag === "pink",
  );
  release();
  expect((await written).ok()).toBe(true);
  expect(sent).toEqual([{ tag: "sky" }, { tag: "pink" }]);
  await expectChosen(page, "Pink");
  await page.reload();
  await expect(namedTag(page, isMobile)).toHaveAccessibleName("tagged pink");
});

test("a tag that the board refuses is taken back, and the menu says so until the next one", async ({
  page,
  isMobile,
  sessions,
}) => {
  const { sid } = await sessions.add();
  await page.route(TAG_ROUTE, (route) =>
    route.fulfill({ status: 500, json: { error: "out of order" } }),
  );
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  const reason = sessionMenu(page).locator(".tag-reason");
  await expect(reason).toHaveCount(0);

  await tagChoice(page, "Lime").click();
  await expect(reason).toHaveText("Could not set the tag. Try again.");
  await expect(reason).toHaveRole("alert");
  await expectChosen(page, "None");
  await expect(namedTag(page, isMobile)).toHaveCount(0);
  await expect(tagChoice(page, "Lime")).toBeFocused();

  await page.unroute(TAG_ROUTE);
  await tagChoice(page, "Lime").click();
  await expect(reason).toHaveCount(0);
  await expect(namedTag(page, isMobile)).toHaveAccessibleName("tagged lime");
  await expectChosen(page, "Lime");
});

test("a tag that the page does not know is shown as none", async ({
  page,
  isMobile,
  sessions,
}) => {
  const replies = await BoardReplies.of(page);
  const { sid } = await sessions.add();
  replies.change((reply) =>
    changeSession(reply, sid, {
      displayedTitle: "Count the atlases",
      tag: "ochre",
    }),
  );
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  await expectChosen(page, "None");
  await expect(namedTag(page, isMobile)).toHaveCount(0);
  await closeSessionMenu(page);
  if (isMobile) await backToList(page);
  const row = rowOfSession(page, sid);
  await expect(row).toHaveAttribute("title", /^Count the atlases/);
  await expect(row).not.toHaveAttribute("title", /tagged/);
  expect((await edgeOf(row)).drawn).toBe(false);
});

/** A title with this many characters, of which the board takes 200 at most. */
const titleOf = (length: number) =>
  "Repair the torn atlases and renumber the shelves of the reading room, "
    .repeat(3)
    .slice(0, length);

const titleInMenu = (page: Page, title: string) =>
  sessionMenu(page).getByRole("heading", {
    name: title,
    exact: true,
    level: 3,
  });

test("a phone's menu begins with the whole of a long title", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "only a phone's menu has the title");
  const { sid, title } = await sessions.add({ title: titleOf(150) });
  await page.goto(`/#${sid}`);

  for (const size of [
    { width: 320, height: 568 },
    { width: 375, height: 667 },
  ])
    await test.step(`${size.width}x${size.height}`, async () => {
      await page.setViewportSize(size);
      await openSessionMenu(page);
      const heading = titleInMenu(page, title);
      await expect(heading).toHaveText(title);
      await expect(heading).toBeInViewport({ ratio: 1 });

      const { width, height, visibleWidth, visibleHeight } =
        await scrollOf(heading);
      expect(width, "the title's width").toBeLessThanOrEqual(visibleWidth);
      expect(height, "the title's height").toBeLessThanOrEqual(visibleHeight);

      const { bottom } = await rectangleOf(heading);
      const others = sessionMenu(page).locator(
        ".pane-body > :not(:first-child)",
      );
      await expect(others).not.toHaveCount(0);
      for (const other of await others.all())
        expect(
          (await rectangleOf(other)).top,
          "what stands below the title",
        ).toBeGreaterThanOrEqual(bottom);
      await closeSessionMenu(page);
    });
});

/** Brings a button of the menu into sight, where "Close" stays too. */
async function reachInMenu(page: Page, id: string): Promise<Locator> {
  const button = sessionMenu(page).locator(id);
  /* To the middle: a scroll just as far as needed goes by whole pixels, and can leave a part of one
     out of sight. */
  await button.evaluate((element) =>
    element.scrollIntoView({ block: "center" }),
  );
  await expect(button).toBeInViewport({ ratio: 1 });
  await expect(sessionMenu(page).locator(".sheet-close")).toBeInViewport({
    ratio: 1,
  });
  return button;
}

const pressInMenu = async (page: Page, id: string) =>
  (await reachInMenu(page, id)).click();

/** Checks that a press would reach the button, and leaves the session as it is. */
const pressForTrial = async (page: Page, id: string) =>
  (await reachInMenu(page, id)).click({ trial: true });

test("under the longest title every button of a phone's menu can be reached and pressed", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "only a phone's menu has the title");
  const { sid, title } = await sessions.add({ title: titleOf(200) });
  expect(title).toHaveLength(200);
  await page.setViewportSize({ width: 320, height: 568 });
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  await expect(titleInMenu(page, title)).toHaveText(title);

  const menu = sessionMenu(page);
  await pressForTrial(page, "#copy-session-id");
  await pressInMenu(page, "#archive");
  await pressForTrial(page, "#archive-confirm");
  await pressInMenu(page, "#archive-keep");
  await pressInMenu(page, "#end-session");
  await pressForTrial(page, "#end-confirm");
  await pressInMenu(page, "#end-cancel");
  await expect(menu.locator("#end-session")).toBeVisible();
  await menu.locator(".sheet-close").click();
  await expect(menu).toBeHidden();
});

for (const { name, wide, size } of [
  { width: 375, height: 667 },
  { width: 320, height: 568 },
].flatMap((size) => [
  { name: "the default font", wide: false, size },
  { name: "a wide font", wide: true, size },
]))
  test(`in ${name} every entry of a ${size.width}x${size.height} phone's menu has whole words and can be pressed`, async ({
    page,
    isMobile,
    sessions,
  }) => {
    test.skip(!isMobile, "only a phone's menu is this narrow");
    let windows = 0;
    await page.route(WINDOW_ROUTE, (route) => {
      windows += 1;
      return route.fulfill({ json: {} });
    });
    const replies = await BoardReplies.of(page);
    const { sid } = await sessions.add({ title: titleOf(150) });
    replies.change((reply) =>
      changeSession(reply, sid, {
        name: "opening-hours-of-every-branch-".repeat(5),
        tag: "teal",
        silenced: { since: new Date().toISOString() },
      }),
    );
    await answerControls(page, sid, { pausable: true });
    await page.setViewportSize(size);
    await page.goto(`/#${sid}`);
    if (wide) await useWideFont(page);
    await openSessionMenu(page);

    const menu = sessionMenu(page);
    for (const id of [
      "#session-pause",
      "#session-force-pause",
      "#session-silence",
      "#session-attach-copy",
      "#session-window",
      "#copy-session-id",
      "#archive",
      "#end-session",
    ]) {
      await pressForTrial(page, id);
      const { height } = await rectangleOf(menu.locator(id));
      expect(height, `the height of ${id}`).toBeGreaterThanOrEqual(44);
    }
    for (const part of await menu
      .locator(".control-actions :is(.btn, .entry-says)")
      .all()) {
      const { width, height, visibleWidth, visibleHeight } =
        await scrollOf(part);
      expect(width, `the width of ${part}`).toBeLessThanOrEqual(visibleWidth);
      expect(height, `the height of ${part}`).toBeLessThanOrEqual(
        visibleHeight,
      );
    }

    const body = menu.locator(".pane-body");
    const { height, visibleHeight } = await scrollOf(body);
    expect(height, "the height of what the sheet holds").toBeGreaterThan(
      visibleHeight,
    );
    /* A press in a test also scrolls what the reader of the page cannot. */
    await expect(body).toHaveCSS("overflow-y", "auto");

    await pressInMenu(page, "#end-session");
    await expect(menu.locator("#end-confirm")).toBeVisible();
    await pressInMenu(page, "#end-cancel");
    await expect(menu.locator("#end-session")).toBeVisible();
    await pressInMenu(page, "#archive");
    await expect(menu.locator("#archive-confirm")).toBeVisible();
    await pressInMenu(page, "#archive-keep");
    await expect(menu.locator("#archive")).toBeVisible();
    await pressInMenu(page, "#session-window");
    await expect(windowLine(page)).toHaveText("A window opened on the desktop");
    await expect(menu).toBeVisible();
    expect(windows).toBe(1);
  });

test("in a wide font the bar of a narrow phone has room around its lines, and the menu begins under it", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "only a phone has the bar");
  const replies = await BoardReplies.of(page);
  const { sid } = await sessions.add({ title: titleOf(150) });
  replies.change((reply) =>
    changeSession(reply, sid, {
      tag: "teal",
      silenced: { since: new Date().toISOString() },
    }),
  );
  await page.setViewportSize({ width: 320, height: 568 });
  await page.goto(`/#${sid}`);
  await useWideFont(page);
  await openSessionMenu(page);

  const bar = page.locator("#phone-bar");
  const name = page.locator("#bar-name");
  const state = page.locator("#bar-state");
  const { top, bottom } = await rectangleOf(bar);
  const title = await rectangleOf(name);
  const bell = await rectangleOf(bar.locator(".bar-tagged > .grouped-mark"));
  const words = await rectangleOf(state);

  expect(title.height, "two lines of the title").toBeGreaterThanOrEqual(40);
  expect(title.top, "the room above").toBeGreaterThanOrEqual(top + 4);
  expect(words.top).toBeGreaterThanOrEqual(title.bottom);
  expect(words.height, "the state line").toBeGreaterThan(0);
  expect(words.bottom, "the room below").toBeLessThanOrEqual(bottom - 4);
  expect(bell.left).toBeGreaterThanOrEqual(title.right);
  expect(bell.top).toBeGreaterThanOrEqual(title.top);
  expect(bell.bottom).toBeLessThanOrEqual(title.bottom);

  /* The menu comes up from below, so where it is at rest is waited for. */
  await expect
    .poll(async () => {
      const sheet = await rectangleOf(sessionMenu(page));
      return Math.round(sheet.bottom);
    })
    .toBe(568);
  expect((await rectangleOf(sessionMenu(page))).top).toBeGreaterThanOrEqual(
    bottom,
  );
});

const placesBar = (page: Page) => page.locator("#places-bar");

/** The menu is whole in the window and ends at least 8 px above the bar of the places. */
async function expectMenuAboveBar(page: Page): Promise<void> {
  await expect(placesBar(page)).toBeVisible();
  const bar = await rectangleOf(placesBar(page));
  expect(bar.height, "the bar's height").toBeGreaterThan(0);
  const menu = await rectangleOf(sessionMenu(page));
  expect(menu.top, "the menu's upper edge").toBeGreaterThanOrEqual(0);
  expect(
    bar.top - menu.bottom,
    "from the menu down to the bar",
  ).toBeGreaterThanOrEqual(8);
  await expect(sessionMenu(page).locator(".sheet-close")).toBeInViewport({
    ratio: 1,
  });
}

for (const { name, length } of [
  { name: "the longest title", length: 200 },
  { name: "a title of one line", length: 15 },
])
  test(`on a phone on its side the menu ends above the bar of the places, with ${name}`, async ({
    page,
    isMobile,
    sessions,
    terminal,
  }) => {
    test.skip(!isMobile, "the bar of the places is a phone's");
    const { sid, title } = await sessions.add({
      title: titleOf(length),
      items: shelves(),
      initiative: {
        name: "catalogue-migration",
        phases: [{ title: "Export the records", status: "in_progress" }],
      },
    });
    expect(title).toHaveLength(length);
    await page.setViewportSize({ width: 844, height: 390 });
    await openControl(page, terminal, sid);

    for (const place of ["control", "items", "initiative"] as const)
      await test.step(place, async () => {
        await openPlace(page, place);
        await openSessionMenu(page);
        await expect(titleInMenu(page, title)).toHaveText(title);
        await expectMenuAboveBar(page);

        await pressInMenu(page, "#end-session");
        await expect(sessionMenu(page).locator("#end-confirm")).toBeVisible();
        await expectMenuAboveBar(page);
        await pressForTrial(page, "#end-confirm");
        await pressInMenu(page, "#end-cancel");
        await pressForTrial(page, "#end-session");
        await closeSessionMenu(page);
      });
  });

test("a phone's menu goes above the bar of the places as the phone is turned on its side, and back over it", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "the bar of the places is a phone's");
  const { sid } = await sessions.add({ title: titleOf(200) });
  const upright = { width: 390, height: 844 };
  await page.setViewportSize(upright);
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  const lowerEdge = async () => (await rectangleOf(sessionMenu(page))).bottom;
  await expect.poll(lowerEdge).toBeCloseTo(upright.height, 0);

  await page.setViewportSize({ width: 844, height: 390 });
  await expect(() => expectMenuAboveBar(page)).toPass({ timeout: 5000 });
  await pressForTrial(page, "#end-session");

  await page.setViewportSize(upright);
  await expect.poll(lowerEdge).toBeCloseTo(upright.height, 0);
});

test("in a phone's narrow window the menu reaches the lower edge and covers the bar of the places", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "the bar of the places is a phone's");
  const { sid } = await sessions.add();
  await page.setViewportSize({ width: 375, height: 667 });
  await page.goto(`/#${sid}`);
  await expect(placesBar(page)).toBeVisible();
  const bar = await rectangleOf(placesBar(page));
  expect(bar.height, "the bar's height").toBeGreaterThan(0);

  await openSessionMenu(page);
  const menu = await rectangleOf(sessionMenu(page));
  expect(menu.bottom, "the lower edge").toBeCloseTo(667, 0);
  expect(menu.width, "the width").toBeCloseTo(375, 0);
  /* A hit on the dialog itself would only be the dimmed page. */
  expect(
    await sessionMenu(page)
      .locator(".sheet-box")
      .evaluate(
        (box, { x, y }) => box.contains(document.elementFromPoint(x, y)),
        { x: (bar.left + bar.right) / 2, y: (bar.top + bar.bottom) / 2 },
      ),
    "what the menu holds covers the bar",
  ).toBe(true);
});

test("the keyboard goes through the buttons of a phone's menu and passes over its title", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "only a phone's menu has the title");
  const { sid, title } = await sessions.add();
  await answerControls(page, sid, { pausable: true });
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  const menu = sessionMenu(page);
  const tag = tagChoice(page, "None");
  await expect(titleInMenu(page, title)).toBeVisible();
  await expect(menu.locator("#session-pause")).toBeVisible();
  await expect(tag).toBeFocused();

  const below = [
    "#session-pause",
    "#session-force-pause",
    "#session-silence",
    "#session-attach-copy",
    "#session-window",
    "#copy-session-id",
    "#archive",
    "#end-session",
  ];
  for (const id of below) {
    await page.keyboard.press("Tab");
    await expect(menu.locator(id)).toBeFocused();
  }
  for (const id of below.toReversed().slice(1)) {
    await page.keyboard.press("Shift+Tab");
    await expect(menu.locator(id)).toBeFocused();
  }
  await page.keyboard.press("Shift+Tab");
  await expect(tag).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(menu.locator(".sheet-close")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(tag).toBeFocused();
});

test("on a desk the menu does not repeat the title of the header above it", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(isMobile, "a phone's menu has the title");
  const { sid, title } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  await expect(sessionMenu(page).locator("#archive")).toBeVisible();
  await expect(sessionMenu(page).getByRole("heading")).toHaveCount(0);
  await expect(sessionMenu(page)).not.toContainText(title);
});

const WINDOW_ROUTE = /\/api\/sessions\/[^/]+\/window$/;
const windowEntry = (page: Page) =>
  sessionMenu(page).locator("#session-window");
/** What the menu says of the press for a window that did not fail. */
const windowLine = (page: Page) =>
  sessionMenu(page).locator("#attach-actions").getByRole("status");

/** On how many lines each place in `element` that reads `name` stands. */
const linesOfName = (element: Locator, name: string) =>
  element.evaluate((element, name) => {
    const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    const texts: Text[] = [];
    while (walker.nextNode()) texts.push(walker.currentNode as Text);
    /* The text node and the offset in it of a character of the element's text. */
    const characterAt = (offset: number): [Text, number] => {
      for (const text of texts) {
        if (offset < text.length) return [text, offset];
        offset -= text.length;
      }
      throw new Error("past the end of the text");
    };
    const all = element.textContent!;
    const lines: number[] = [];
    for (
      let at = all.indexOf(name);
      at >= 0;
      at = all.indexOf(name, at + name.length)
    ) {
      const range = document.createRange();
      range.setStart(...characterAt(at));
      const [last, offset] = characterAt(at + name.length - 1);
      range.setEnd(last, offset + 1);
      const tops = Array.from(range.getClientRects())
        .filter(({ width }) => width > 0)
        .map(({ top }) => Math.round(top));
      lines.push(new Set(tops).size);
    }
    return lines;
  }, name);

/** How far the line ends above the lower edge of what scrolls it. */
const roomBelow = (line: Locator) =>
  line.evaluate((element) => {
    let box = element.parentElement!;
    while (!/auto|scroll/.test(getComputedStyle(box).overflowY))
      box = box.parentElement!;
    return (
      box.getBoundingClientRect().bottom -
      element.getBoundingClientRect().bottom
    );
  });

/** How far everything around an element is scrolled. */
const scrollsAround = (element: Locator) =>
  element.evaluate((element) => {
    const tops: number[] = [];
    for (let box = element.parentElement; box; box = box.parentElement)
      tops.push(box.scrollTop);
    return tops;
  });

const POWERED_OFF =
  "A window opened, but the monitors are powered off, so it has no workspace of its own; it will appear on the workspace a monitor shows when the monitors come on";

for (const { what, phone, size, status, reply } of [
  {
    what: "the sentence on a window",
    phone: true,
    size: { width: 375, height: 667 },
    status: 200,
    reply: { window: { outcome: "waiting", says: POWERED_OFF } },
  },
  {
    what: "the sentence on a window",
    phone: false,
    size: { width: 1400, height: 420 },
    status: 200,
    reply: { window: { outcome: "waiting", says: POWERED_OFF } },
  },
  {
    what: "why there is no window",
    phone: true,
    size: { width: 375, height: 667 },
    status: 409,
    reply: { error: "No window can be opened: there is no desktop" },
  },
])
  test(`a press at the lower edge of a ${size.width}x${size.height} window brings ${what} into sight`, async ({
    page,
    isMobile,
    sessions,
  }) => {
    test.skip(isMobile !== phone, "the size is the other device's");
    await page.route(WINDOW_ROUTE, (route) =>
      route.fulfill({ status, json: reply }),
    );
    const { sid } = await sessions.add();
    if (phone) await answerControls(page, sid, { pausable: true });
    await page.setViewportSize(size);
    await page.goto(`/#${sid}`);
    await openSessionMenu(page);
    if (phone)
      await expect(sessionMenu(page).locator("#session-pause")).toBeVisible();

    await windowEntry(page).evaluate((entry) =>
      entry.scrollIntoView({ block: "end" }),
    );
    await windowEntry(page).click();

    const line = sessionMenu(page).locator(".window-line");
    await expect(line).toHaveText(reply.error ?? POWERED_OFF);
    await expect(line).toBeInViewport({ ratio: 1 });
    expect(await roomBelow(line), "the room below").toBeGreaterThanOrEqual(8);
    await expect(windowEntry(page)).toBeFocused();
  });

test("nothing scrolls for a line on a window that is in sight already", async ({
  page,
  isMobile,
  sessions,
}) => {
  await page.route(WINDOW_ROUTE, (route) => route.fulfill({ json: {} }));
  const { sid } = await sessions.add();
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  await expect(windowEntry(page)).toBeInViewport({ ratio: 1 });
  const before = await scrollsAround(windowEntry(page));

  await windowEntry(page).click();
  await expect(windowLine(page)).toHaveText("A window opened on the desktop");
  await expect(windowLine(page)).toBeInViewport({ ratio: 1 });
  expect(await scrollsAround(windowEntry(page))).toEqual(before);
});

test("the name of an output is not broken in the line on a window", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(isMobile, "a name falls at the end of a line in the desk's panel");
  const says = "A window opened on workspace 7 of DP-3";
  await page.route(WINDOW_ROUTE, (route) =>
    route.fulfill({
      json: { window: { outcome: "opened", output: "DP-3", says } },
    }),
  );
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);

  await windowEntry(page).click();
  await expect(windowLine(page)).toHaveText(says);
  expect(await linesOfName(windowLine(page), "DP-3")).toEqual([1]);
  expect(await windowLine(page).textContent()).toBe(says);
});

test("on a desk the entry for a window is one line", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(isMobile, "the desk's panel has the width in question");
  test.skip(suiteFont() !== undefined, "a wide font may wrap the words");
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);

  const entry = windowEntry(page);
  const words = (await entry.textContent())!;
  expect(await linesOfName(entry, words), words).toEqual([1]);
});

test(
  "the menu of a live session with a name says how to join it and offers a window, above Archive",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const replies = await BoardReplies.of(page);
    const { sid } = await sessions.add();
    await page.goto(`/#${sid}`);
    await openSessionMenu(page);

    const menu = sessionMenu(page);
    await expect(menu.locator("#session-attach code")).toHaveText(
      `agent-board attach ${sid}`,
    );
    await expect(menu.locator("#session-attach-copy")).toHaveText("Copy");
    await expect(windowEntry(page)).toHaveText("Open a window on the desktop");
    const below = async (id: string) =>
      (await rectangleOf(menu.locator(id))).top;
    expect(await below("#session-attach")).toBeLessThan(
      await below("#session-window"),
    );
    expect(await below("#session-window")).toBeLessThan(
      await below("#copy-session-id"),
    );
    expect(await below("#copy-session-id")).toBeLessThan(
      await below("#archive"),
    );

    for (const fields of [{ name: undefined }, { live: false }]) {
      await closeSessionMenu(page);
      replies.change((reply) => changeSession(reply, sid, fields));
      await page.reload();
      await openSessionMenu(page);
      await expect(menu.locator("#archive")).toBeVisible();
      await expect(menu.locator("#session-attach")).toHaveCount(0);
      await expect(windowEntry(page)).toHaveCount(0);
    }
  },
);

test(
  "a window is asked for once, and the menu says that it is being opened and then that it opened",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const sent: unknown[] = [];
    let answer!: () => void;
    const answered = new Promise<void>((resolve) => (answer = resolve));
    await page.route(WINDOW_ROUTE, async (route) => {
      sent.push(route.request().postDataJSON());
      await answered;
      await route.fulfill({ json: {} });
    });
    const { sid } = await sessions.add();
    await page.goto(`/#${sid}`);
    await openSessionMenu(page);

    await windowEntry(page).click();
    await expect(windowEntry(page)).toHaveAttribute("aria-disabled", "true");
    await expect(windowLine(page)).toHaveText(
      "Opening a window on the desktop…",
    );
    await windowEntry(page).click({ force: true });
    answer();
    await expect(windowLine(page)).toHaveText("A window opened on the desktop");
    await expect(windowEntry(page)).not.toHaveAttribute("aria-disabled");
    await expect(windowEntry(page)).toBeFocused();
    expect(sent).toEqual([{}]);
  },
);

for (const { window, notice } of [
  {
    window: {
      outcome: "opened",
      output: "DP-3",
      workspace: "7",
      newWorkspace: true,
      says: "A window opened on workspace 7 of DP-3",
    },
    notice: false,
  },
  {
    window: {
      outcome: "waiting",
      says: "A window opened, but the monitors are powered off, so it has no workspace of its own; it will appear on the workspace a monitor shows when the monitors come on",
    },
    notice: true,
  },
  {
    window: {
      outcome: "alreadyOpen",
      says: "A window the board opened for this session is still open on the desktop; no other was opened",
    },
    notice: true,
  },
])
  test(
    `the menu stays open and says what a press for a window did: ${window.outcome}`,
    { tag: "@any-size" },
    async ({ page, sessions }) => {
      await page.route(WINDOW_ROUTE, (route) =>
        route.fulfill({ json: { window } }),
      );
      const { sid } = await sessions.add();
      await page.goto(`/#${sid}`);
      await openSessionMenu(page);

      await windowEntry(page).click();
      await expect(windowLine(page)).toHaveText(window.says);
      await expect(windowLine(page)).toContainClass(
        notice ? "entry-says notice" : "entry-says",
      );
      if (!notice) await expect(windowLine(page)).not.toContainClass("notice");
      await expect(sessionMenu(page)).toBeVisible();
      await expect(windowEntry(page)).toBeFocused();
      await expect(
        sessionMenu(page).locator("#attach-actions").getByRole("alert"),
      ).toHaveCount(0);

      await closeSessionMenu(page);
      await openSessionMenu(page);
      await expect(windowEntry(page)).toBeVisible();
      await expect(windowLine(page)).toHaveCount(0);
    },
  );

test(
  "another press for a window takes away what the last one said",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const says = "A window opened on workspace 7 of DP-3";
    let presses = 0;
    let answer!: () => void;
    const answered = new Promise<void>((resolve) => (answer = resolve));
    await page.route(WINDOW_ROUTE, async (route) => {
      presses += 1;
      if (presses === 1)
        return route.fulfill({ json: { window: { outcome: "opened", says } } });
      await answered;
      return route.fulfill({ status: 503, json: { error: "made-up refusal" } });
    });
    const { sid } = await sessions.add();
    await page.goto(`/#${sid}`);
    await openSessionMenu(page);

    await windowEntry(page).click();
    await expect(windowLine(page)).toHaveText(says);
    await windowEntry(page).click();
    await expect(windowLine(page)).toHaveText(
      "Opening a window on the desktop…",
    );
    answer();
    await expect(
      sessionMenu(page).locator("#attach-actions").getByRole("alert"),
    ).toHaveText("made-up refusal");
    await expect(windowLine(page)).toHaveCount(0);
  },
);

test(
  "markup in what the server says of a window is shown as it is written",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const output = '<b id="bold">7</b>';
    const says = `A window opened on workspace ${output} of DP-3`;
    await page.route(WINDOW_ROUTE, (route) =>
      route.fulfill({
        json: { window: { outcome: "opened", output, says } },
      }),
    );
    const { sid } = await sessions.add();
    await page.goto(`/#${sid}`);
    await openSessionMenu(page);

    await windowEntry(page).click();
    await expect(windowLine(page)).toHaveText(says);
    expect(await windowLine(page).textContent()).toBe(says);
    await expect(page.locator("#bold")).toHaveCount(0);
  },
);

test("in a wide font the longest sentence on a window stays inside a phone's menu", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "only a phone's menu is this narrow");
  const says =
    "The window opened on DP-3 (Maker Model 0001), because the session output DP-9 is not connected; A window opened on workspace 7 of DP-3, not on a new workspace; it was left there";
  const window = {
    outcome: "opened",
    output: "DP-3",
    fallback: { configured: "DP-9", reason: "notConnected", used: "DP-3" },
    says,
  };
  await page.route(WINDOW_ROUTE, (route) =>
    route.fulfill({ json: { window } }),
  );
  const { sid } = await sessions.add();
  await page.setViewportSize({ width: 375, height: 667 });
  await page.goto(`/#${sid}`);
  await useWideFont(page);
  await openSessionMenu(page);

  await pressInMenu(page, "#session-window");
  const line = windowLine(page);
  await expect(line).toHaveText(says);
  const { width, height, visibleWidth, visibleHeight } = await scrollOf(line);
  expect(width, "the width of the sentence").toBeLessThanOrEqual(visibleWidth);
  expect(height, "the height of the sentence").toBeLessThanOrEqual(
    visibleHeight,
  );
  const sheet = await rectangleOf(sessionMenu(page));
  const { left, right } = await rectangleOf(line);
  expect(left).toBeGreaterThanOrEqual(sheet.left);
  expect(right).toBeLessThanOrEqual(sheet.right);
  expect(await line.textContent()).toBe(says);
  await pressForTrial(page, "#archive");
  await pressForTrial(page, "#end-session");
  /* Where a line ends depends on the width, so at some of these one ends at a name. */
  for (let width = 320; width <= 430; width += 5) {
    await page.setViewportSize({ width, height: 667 });
    expect(await linesOfName(line, "DP-3"), `DP-3 at ${width}`).toEqual([1, 1]);
    expect(await linesOfName(line, "DP-9"), `DP-9 at ${width}`).toEqual([1]);
  }
});

test(
  "a window that could not be opened is said in the menu, in the server's words",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const words = "No window can be opened: there is no desktop";
    await page.route(WINDOW_ROUTE, (route) =>
      route.fulfill({ status: 409, json: { error: words } }),
    );
    const { sid } = await sessions.add();
    await page.goto(`/#${sid}`);
    await openSessionMenu(page);

    await windowEntry(page).click();
    await expect(sessionMenu(page).getByRole("alert")).toHaveText(words);
    await expect(sessionMenu(page)).toBeVisible();

    await closeSessionMenu(page);
    await openSessionMenu(page);
    await expect(sessionMenu(page).getByRole("alert")).toHaveCount(0);
  },
);

/** Takes the clipboard API away, and keeps on the document what the browser itself copies: the
    selection of the field that the copy starts in. */
const withoutClipboardApi = (page: Page) =>
  page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", { value: undefined });
    document.addEventListener("copy", ({ target }) => {
      if (target instanceof HTMLTextAreaElement)
        document.documentElement.dataset.copied = target.value.slice(
          target.selectionStart,
          target.selectionEnd,
        );
    });
  });

test("over plain HTTP the command is copied from within a phone's menu", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "a phone reaches the board without the clipboard API");
  await withoutClipboardApi(page);
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);

  const copy = sessionMenu(page).locator("#session-attach-copy");
  await copy.click();
  await expect(page.locator("html")).toHaveAttribute(
    "data-copied",
    `agent-board attach ${sid}`,
  );
  await expect(copy).toHaveText("Copied");
  await expect(copy).toBeFocused();
  await expect(page.locator("textarea.clipboard-buffer")).toHaveCount(0);
  await expect(copy).toHaveText("Copy");
});

test("Copy session ID copies the whole id, says so for a moment and leaves the menu and the page where they were", async ({
  page,
  sessions,
}, { project }) => {
  const copied = await standInForClipboard(page);
  const { sid } = await sessions.add({ items: shelves(40) });
  await page.goto(`/#${sid}`);
  await expect(rowOf(page, "shelf-40")).toHaveCount(1);
  await openSessionMenu(page);
  /* A desk's menu scrolls with the lists, so they are scrolled no further than leaves the entry in
     sight, and only now: the press that opens the menu brings the header into sight. */
  const scroller = listsScroller(page, project.name);
  await scroller.evaluate((element) =>
    element.scrollBy({ top: 100, behavior: "instant" }),
  );
  const place = await scrollOf(scroller);
  expect(place.top, "the lists are scrolled").toBeGreaterThan(0);
  await expect(idEntry(page)).toBeInViewport({ ratio: 1 });

  await expect(idText(page)).toHaveText(sid);
  await expect(idEntry(page)).toHaveText("Copy session ID");
  await idEntry(page).click();
  await expect(idEntry(page)).toHaveText("Copied");
  expect(await copied()).toEqual([sid]);
  await expect(sessionMenu(page)).toBeVisible();
  await expect(idEntry(page)).toBeFocused();
  expect((await scrollOf(scroller)).top).toBe(place.top);
  await expect(idEntry(page)).toHaveText("Copy session ID");
  expect((await scrollOf(scroller)).top).toBe(place.top);
});

test("over plain HTTP the session's id is copied from within the menu", async ({
  page,
  sessions,
}) => {
  await withoutClipboardApi(page);
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);

  await idEntry(page).click();
  await expect(page.locator("html")).toHaveAttribute("data-copied", sid);
  await expect(idEntry(page)).toHaveText("Copied");
  await expect(idEntry(page)).toBeFocused();
  await expect(page.locator("textarea.clipboard-buffer")).toHaveCount(0);
});

test("an id that could not be copied is left to be selected, until a copy succeeds or the menu closes", async ({
  page,
  sessions,
}) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", { value: undefined });
    document.execCommand = () => false;
  });
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  const refusal = sessionMenu(page).getByRole("alert");
  const failure = "Could not be copied. Select the id above.";

  await idEntry(page).click();
  await expect(refusal).toHaveText(failure);
  await expect(idEntry(page)).toHaveText("Copy session ID");
  await expect(idText(page)).toHaveText(sid);
  await expect(idText(page)).toHaveCSS("user-select", "text");
  const selected = await idText(page).evaluate((id) => {
    getSelection()!.selectAllChildren(id);
    return getSelection()!.toString();
  });
  expect(selected).toBe(sid);

  await page.evaluate(() => (document.execCommand = () => true));
  await idEntry(page).click();
  await expect(idEntry(page)).toHaveText("Copied");
  await expect(refusal).toHaveCount(0);

  await page.evaluate(() => (document.execCommand = () => false));
  await idEntry(page).click();
  await expect(refusal).toHaveText(failure);
  await closeSessionMenu(page);
  await openSessionMenu(page);
  await expect(idEntry(page)).toBeVisible();
  await expect(refusal).toHaveCount(0);
});

test(
  "the menu of an ended session copies the session's own id",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const copied = await standInForClipboard(page);
    const [, ended] = await sessions.addAll([{}, { ended: true }]);
    await page.goto(`/#${ended.sid}`);
    await openSessionMenu(page);

    await expect(idText(page)).toHaveText(ended.sid);
    await idEntry(page).click();
    await expect(idEntry(page)).toHaveText("Copied");
    expect(await copied()).toEqual([ended.sid]);
    await expect(anyEnd(page)).toHaveCount(0);
  },
);

test("a long session id wraps whole inside a narrow phone's menu", async ({
  page,
  isMobile,
  board,
}) => {
  test.skip(!isMobile, "only a phone's menu is this narrow");
  /* The made-up ids of the other tests fit on a line, and this one has no place to break at. */
  const sessions = new TestSessions(board, "7e41c9a2".repeat(12));
  try {
    const { sid } = await sessions.add();
    await page.setViewportSize({ width: 320, height: 568 });
    await page.goto(`/#${sid}`);
    await openSessionMenu(page);

    await expect(idText(page)).toHaveText(sid);
    for (const part of [
      idText(page),
      sessionMenu(page).locator(".pane-body"),
      page.locator("html"),
    ]) {
      const { width, visibleWidth } = await scrollOf(part);
      expect(width, `the width of ${part}`).toBeLessThanOrEqual(visibleWidth);
    }
    const { height, lineHeight } = await idText(page).evaluate((id) => ({
      height: id.getBoundingClientRect().height,
      lineHeight: parseFloat(getComputedStyle(id).lineHeight),
    }));
    expect(height, "more than one line").toBeGreaterThan(1.5 * lineHeight);
  } finally {
    /* The page would go on asking for a session that is gone. */
    await page.goto("about:blank");
    await sessions.removeAll();
  }
});

/** A box for each line that the words before the name stand on. */
const linesOfWords = (command: Locator) =>
  command.evaluate((code) => {
    const range = document.createRange();
    range.setStart(code.firstChild!, 0);
    range.setEnd(code.firstChild!, "agent-board attach".length);
    return Array.from(range.getClientRects(), ({ height }) => ({ height }));
  });

for (const { name, wide } of [
  { name: "the default font", wide: false },
  { name: "a wide font", wide: true },
])
  test(`in ${name} a long name breaks inside a narrow phone's menu`, async ({
    page,
    isMobile,
    sessions,
  }) => {
    test.skip(!isMobile, "only a phone's menu is this narrow");
    const long = "opening-hours-of-every-branch-".repeat(5);
    const replies = await BoardReplies.of(page);
    const { sid } = await sessions.add();
    replies.change((reply) => changeSession(reply, sid, { name: long }));
    await page.setViewportSize({ width: 320, height: 568 });
    await page.goto(`/#${sid}`);
    if (wide) await useWideFont(page);
    await openSessionMenu(page);

    const command = sessionMenu(page).locator("#session-attach code");
    await expect(command).toHaveText(`agent-board attach ${long}`);
    for (const part of [command, sessionMenu(page).locator(".pane-body")]) {
      const { width, visibleWidth } = await scrollOf(part);
      expect(width, `the width of ${part}`).toBeLessThanOrEqual(visibleWidth);
    }
    const box = await rectangleOf(sessionMenu(page).locator("#session-attach"));
    expect((await rectangleOf(command)).width).toBeCloseTo(box.width, 0);
    expect(
      await linesOfWords(command),
      "the lines of the words before the name",
    ).toHaveLength(1);
    await pressForTrial(page, "#session-attach-copy");
  });

test("a command that fits its place is on one line in a narrow phone's menu", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "only a phone's menu is this narrow");
  const replies = await BoardReplies.of(page);
  const { sid } = await sessions.add();
  replies.change((reply) =>
    changeSession(reply, sid, { name: "opening-hours" }),
  );
  await page.setViewportSize({ width: 320, height: 568 });
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);

  const command = sessionMenu(page).locator("#session-attach code");
  await expect(command).toHaveText("agent-board attach opening-hours");
  const [words] = await linesOfWords(command);
  expect((await rectangleOf(command)).height).toBeLessThan(1.5 * words.height);
});
