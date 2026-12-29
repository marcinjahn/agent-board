import type { Page } from "@playwright/test";

import { runUntil } from "./control-view";
import { backToList, openSessionMenu, sessionMenu } from "./navigation";
import {
  listsScroller,
  poll,
  rowOf,
  scrollRowTo,
  sessionName,
  shelves,
} from "./overview";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";

const HOME = "/home/reader";
const NAME = "opening-hours-1";

/** Stands in for the part of the server that starts sessions. Returns what the page posted. */
async function scriptStarts(page: Page) {
  const posted: unknown[] = [];
  await page.route(/\/api\/start$/, (route) => {
    if (route.request().method() === "GET")
      return route.fulfill({
        json: {
          available: true,
          reason: null,
          startNotice: null,
          home: HOME,
          recentDirectories: [`${HOME}/opening-hours`, `${HOME}/catalogue`],
          cageModes: ["normal", "strict"],
          defaultCageMode: "normal",
        },
      });
    posted.push(route.request().postDataJSON());
    return route.fulfill({ json: { name: NAME } });
  });
  await page.route(/\/api\/directories(\?|$)/, (route) =>
    route.fulfill({
      json: {
        path: HOME,
        parent: "/home",
        directories: Array.from(
          { length: 60 },
          (_, index) => `branch-${index}`,
        ),
      },
    }),
  );
  await page.route(/\/api\/board(\?|$)/, async (route) => {
    const response = await route.fetch();
    const board = await response.json();
    if (posted.length)
      board.starting = [{ name: NAME, directory: `${HOME}/opening-hours` }];
    await route.fulfill({ response, json: board });
  });
  return posted;
}

/** A phone's button for a new session stands under its sessions list. */
async function openForm(page: Page, project: string) {
  if (project === "phone") await backToList(page);
  await page.locator("#start-open").click();
  await expect(page.locator("#start-directory")).toBeVisible();
}

test("the start form lies over the page, which keeps its place while the form scrolls", async ({
  page,
  sessions,
}, testInfo) => {
  const project = testInfo.project.name;
  await scriptStarts(page);
  const { sid } = await sessions.add({ items: shelves(40) });
  await page.goto(`/#${sid}`);
  const scroller = listsScroller(page, project);
  await scrollRowTo(scroller, rowOf(page, "shelf-10"), 250);
  const { top: place } = await scrollOf(scroller);
  const terminal = page.locator("#terminal-frame");
  const before = project === "desk" ? await rectangleOf(terminal) : null;

  /* A phone's button leads away from the session, so the key opens the form over it. */
  if (project === "phone") {
    await page.keyboard.press("n");
    await expect(page.locator("#start-directory")).toBeVisible();
  } else await openForm(page, project);

  const panel = page.locator("#start-panel");
  const over = await rectangleOf(panel);
  const window = page.viewportSize()!;
  expect(over.right).toBeCloseTo(window.width, 0);
  expect(over.bottom).toBeCloseTo(window.height, 0);
  if (project === "desk") {
    const list = await rectangleOf(page.locator("#sessions"));
    expect(over.top).toBe(0);
    expect(over.left, "the sessions list stays in view").toBeGreaterThanOrEqual(
      list.right - 1,
    );
    expect(await rectangleOf(terminal), "the terminal keeps its size").toEqual(
      before,
    );
  } else {
    const bar = await rectangleOf(page.locator("#phone-bar"));
    expect(over.top, "the form begins under the bar").toBeCloseTo(
      bar.bottom,
      0,
    );
    expect(over.left).toBe(0);
    const submit = page.locator("#start-submit");
    await submit.scrollIntoViewIfNeeded();
    expect(
      await submit.evaluate((button) => {
        const { left, top, width, height } = button.getBoundingClientRect();
        return button.contains(
          document.elementFromPoint(left + width / 2, top + height / 2),
        );
      }),
      "nothing lies over the form's button",
    ).toBe(true);
  }

  await page.getByRole("button", { name: "Browse" }).click();
  await expect(page.locator("#start-browser")).toContainText("branch-59");
  const list = page.locator("#start-browser .path-list");
  await list.hover();
  const wheeled = () =>
    Promise.all([scrollOf(panel), scrollOf(list)]).then(
      ([outer, inner]) => outer.top + inner.top,
    );
  const from = await wheeled();
  await page.mouse.wheel(0, 200);
  await expect.poll(wheeled, "the form scrolls").toBeGreaterThan(from);
  await page.mouse.wheel(0, 20000);
  await page.mouse.wheel(0, 20000);
  await expect(
    page.getByRole("button", { name: "branch-59" }),
  ).toBeInViewport();
  expect((await scrollOf(scroller)).top, "the page behind").toBe(place);

  await page.keyboard.press("Escape");
  await expect(panel).toBeHidden();
  expect((await scrollOf(scroller)).top).toBe(place);
});

test("a start leads to the starting session's terminal, to which the page types nothing", async ({
  page,
  sessions,
  terminal,
}, testInfo) => {
  const posted = await scriptStarts(page);
  const { sid } = await sessions.add();
  terminal.screen = "Do you trust the files in this folder?";
  await page.clock.install();
  await page.goto(`/#${sid}`);
  await openForm(page, testInfo.project.name);

  if (testInfo.project.name === "phone")
    await test.step("on a tablet the form stands in the middle", async () => {
      const phone = page.viewportSize()!;
      await page.setViewportSize({ width: 744, height: 1133 });
      const panel = await rectangleOf(page.locator("#start-panel"));
      const card = await rectangleOf(page.locator("#start-panel .start-form"));
      const left = card.left - panel.left;
      expect(left, "the form is narrower than the panel").toBeGreaterThan(1);
      expect(Math.abs(left - (panel.right - card.right))).toBeLessThan(1);
      await page.setViewportSize(phone);
    });

  await page.getByRole("button", { name: `${HOME}/opening-hours` }).click();
  await expect(page.locator("#start-directory")).toHaveValue(
    `${HOME}/opening-hours`,
  );
  await page.locator("#start-prompt").fill("Draft the summer hours");
  await page.locator("#start-submit").click();

  await expect(page.locator("#start-panel")).toBeHidden();
  await expect(page.locator("#terminal-frame .xterm-rows")).toContainText(
    "Do you trust the files in this folder?",
  );
  expect(posted).toEqual([
    {
      directory: `${HOME}/opening-hours`,
      location: "cage",
      mode: "normal",
      prompt: "Draft the summer hours",
    },
  ]);
  expect(terminal.asked.at(-1)).toBe(NAME);
  expect(decodeURIComponent(new URL(page.url()).hash)).toContain(
    `starting:${NAME}`,
  );
  await poll(page);
  await poll(page);
  expect(terminal.typed()).toBe("");
});

test("a form left for a session comes back over it when its start fails", async ({
  page,
  isMobile,
  sessions,
}, { project }) => {
  test.skip(!isMobile, "only a phone's form is put aside");
  await scriptStarts(page);
  let fail!: () => void;
  const failed = new Promise<void>((resolve) => (fail = resolve));
  await page.route(/\/api\/start$/, async (route) => {
    if (route.request().method() === "GET") return route.fallback();
    await failed;
    await route.fulfill({
      status: 500,
      json: { error: "No window could be opened", output: "" },
    });
  });
  const { sid, title } = await sessions.add();
  await page.goto("/");
  await page.locator("#start-open").click();
  await page.locator("#start-directory").fill(`${HOME}/catalogue`);
  await page.locator("#start-submit").click();

  await page.evaluate((address) => {
    location.hash = address;
  }, sid);
  const panel = page.locator("#start-panel");
  await expect(panel).toBeHidden();
  fail();

  await expect(panel).toBeVisible();
  await expect(panel).toContainText("No window could be opened");
  await expect(page.locator("#start-directory")).toHaveValue(
    `${HOME}/catalogue`,
  );
  await page.keyboard.press("Escape");
  await expect(panel).toBeHidden();
  const name = sessionName(page, project.name);
  await expect(name).toBeVisible();
  await expect(name).toHaveText(title);
});

test("a starting session that the server no longer knows is said to be so", async ({
  page,
  isMobile,
  terminal,
}) => {
  const directory = `${HOME}/opening-hours`;
  let listed = true;
  await page.route(/\/api\/board(\?|$)/, async (route) => {
    const response = await route.fetch();
    const board = await response.json();
    board.starting = listed ? [{ name: NAME, directory }] : [];
    await route.fulfill({ response, json: board });
  });
  await page.route(`**/api/start/${NAME}`, (route) =>
    route.fulfill({ json: { sid: null, running: true, directory } }),
  );
  await page.clock.install();
  await page.goto(`/#starting:${NAME}`);
  await terminal.connected();

  listed = false;
  terminal.refuse();
  await terminal.close();

  const note =
    `the board server no longer knows ${NAME}; it may still run: ` +
    `agent-board list shows it, agent-board attach ${NAME} joins it, ` +
    `agent-board kill ${NAME} ends it`;
  const state = page.locator("#control-state");
  await runUntil(
    page,
    "the page says it",
    async () => (await state.textContent()) === note,
  );
  if (isMobile) {
    await expect(page.locator("#phone-bar")).toContainText(
      "no longer known; see the menu",
    );
    await openSessionMenu(page);
    await expect(sessionMenu(page).locator(".menu-state")).toHaveText(note);
  } else {
    await expect(state).toBeVisible();
    await expect(state).toHaveText(note);
  }
});
