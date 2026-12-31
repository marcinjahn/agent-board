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

/**
 * Stands in for the part of the server that starts sessions. `offer` is what it says beside what an
 * older server does. Returns what the page posted.
 */
async function scriptStarts(
  page: Page,
  offer: { openWindow?: boolean; [field: string]: unknown } = {},
) {
  const posted: { window?: boolean }[] = [];
  await page.route(/\/api\/start$/, (route) => {
    if (route.request().method() === "GET")
      return route.fulfill({
        json: {
          available: true,
          reason: null,
          startNotice: null,
          home: HOME,
          recentDirectories: [`${HOME}/opening-hours`, `${HOME}/catalogue`],
          locations: ["cage", "host"],
          cageModes: ["normal", "strict"],
          defaultCageMode: "normal",
          ...offer,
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
    const start = posted.at(-1);
    if (start)
      board.starting = [
        {
          name: NAME,
          directory: `${HOME}/opening-hours`,
          ...(!(start.window ?? offer.openWindow ?? true) && {
            withoutWindow: true,
          }),
        },
      ];
    await route.fulfill({ response, json: board });
  });
  return posted;
}

/** A phone's button for a new session stands under its sessions list. */
async function openForm(page: Page, project: string) {
  if (project === "phone") await backToList(page);
  await pressNewSession(page);
}

async function pressNewSession(page: Page) {
  await page.locator("#start-open").click();
  await expect(page.locator("#start-directory")).toBeVisible();
}

test("a machine that cannot start a cage is offered the host only", async ({
  page,
  sessions,
}, { project }) => {
  await scriptStarts(page, { locations: ["host"] });
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openForm(page, project.name);

  const offered = page.locator('input[name="start-location"]');
  await expect(offered).toHaveCount(1);
  await expect(offered).toHaveValue("host");
  await expect(offered).toBeChecked();
  await expect(page.locator("#start-mode-field")).toBeHidden();
});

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
    const strip = await rectangleOf(page.locator("#usage-strip"));
    expect(over.top, "the form begins under the usage strip").toBeCloseTo(
      strip.bottom,
      0,
    );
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
  await expect(page.locator("#starting-attach")).toHaveCount(0);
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

const WITHOUT_WINDOW =
  "The session runs without a window. Use it from the board, or join it later with agent-board attach.";
const NOTICE = "The monitors are off";

/** A server that can start without a window, on a host that can open one too. */
const BOTH_WAYS = {
  openWindow: true,
  startNotice: NOTICE,
  withoutWindow: { available: true, reason: null },
};

const windowSwitch = (page: Page) => page.locator("#start-window");

test("a server that knows no start without a window gets no switch", async ({
  page,
  sessions,
}, { project }) => {
  await scriptStarts(page);
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openForm(page, project.name);

  await expect(page.locator("#start-submit")).toBeEnabled();
  await expect(windowSwitch(page)).toHaveCount(0);
});

for (const openWindow of [true, false])
  test(`each time the form opens, the switch stands as the setting says: ${openWindow}`, async ({
    page,
    sessions,
  }, { project }) => {
    await scriptStarts(page, { ...BOTH_WAYS, openWindow });
    const { sid } = await sessions.add();
    await page.goto(`/#${sid}`);
    await openForm(page, project.name);
    const form = page.locator("#start-panel");
    const words = form.getByText("The session runs without a window.");

    for (let time = 0; time < 2; time += 1) {
      await expect(windowSwitch(page)).toBeChecked({ checked: openWindow });
      await expect(words).toHaveCount(openWindow ? 0 : 1);
      await form.getByText("Open a terminal window").click();
      await expect(windowSwitch(page)).toBeChecked({ checked: !openWindow });
      await expect(words).toHaveCount(openWindow ? 1 : 0);
      if (openWindow) await expect(words).toHaveText(WITHOUT_WINDOW);
      await page.keyboard.press("Escape");
      await expect(form).toBeHidden();
      await pressNewSession(page);
    }
  });

test("a host with no desktop starts a session with the switch off, and says why not with it on", async ({
  page,
  sessions,
  terminal,
}, { project }) => {
  const posted = await scriptStarts(page, {
    ...BOTH_WAYS,
    available: false,
    reason: "there is no desktop",
  });
  let answer!: () => void;
  const answered = new Promise<void>((resolve) => (answer = resolve));
  await page.route(/\/api\/start$/, async (route) => {
    if (route.request().method() === "POST") await answered;
    await route.fallback();
  });
  await page.route(`**/api/start/${NAME}`, (route) =>
    route.fulfill({
      json: { sid: null, running: true, directory: `${HOME}/opening-hours` },
    }),
  );
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openForm(page, project.name);
  await page.locator("#start-directory").fill(`${HOME}/opening-hours`);
  const submit = page.locator("#start-submit");
  const panel = page.locator("#start-panel");

  await expect(submit).toBeDisabled();
  await expect(panel).toContainText(
    "Sessions cannot be started right now: there is no desktop",
  );
  await expect(page.locator("#start-notice")).toHaveCount(0);

  await windowSwitch(page).uncheck();
  await expect(submit).toBeEnabled();
  await expect(panel).not.toContainText("there is no desktop");
  await expect(panel).not.toContainText(NOTICE);

  await submit.click();
  await expect(panel).toContainText("Starting without a window…");
  answer();

  const line = page.locator("#starting-attach");
  const words = `agent-board attach ${NAME} joins it from a terminal`;
  await expect(panel).toBeHidden();
  await expect(line).toBeVisible();
  await expect(line.locator(".command-said")).toHaveText(words);
  expect(posted).toEqual([expect.objectContaining({ window: false })]);

  await page.reload();
  await terminal.connected();
  await expect(line).toBeVisible();
  await expect(line.locator(".command-said")).toHaveText(words);
});

for (const size of [
  { width: 1400, height: 900 },
  { width: 1133, height: 744 },
  { width: 390, height: 844 },
]) {
  const onPhone = size.width < 900;
  const place = onPhone ? "above the terminal" : "in the terminal's header";
  test(`at ${size.width}x${size.height} how to join a session without a window stands ${place}, with Copy`, async ({
    page,
    isMobile,
    terminal,
  }) => {
    test.skip(isMobile !== onPhone, "each size runs where it belongs");
    /* What the browser itself copies: the selection of the field that the copy starts in. */
    await page.addInitScript(() => {
      Object.defineProperty(navigator, "clipboard", { value: undefined });
      document.addEventListener("copy", ({ target }) => {
        if (target instanceof HTMLTextAreaElement)
          document.documentElement.dataset.copied = target.value;
      });
    });
    await scriptStarts(page, { ...BOTH_WAYS, openWindow: false });
    await page.route(/\/api\/board(\?|$)/, async (route) => {
      const response = await route.fetch();
      const board = await response.json();
      board.starting = [
        {
          name: NAME,
          directory: `${HOME}/opening-hours`,
          withoutWindow: true,
        },
      ];
      await route.fulfill({ response, json: board });
    });
    await page.route(`**/api/start/${NAME}`, (route) =>
      route.fulfill({
        json: { sid: null, running: true, directory: `${HOME}/opening-hours` },
      }),
    );
    await page.setViewportSize(size);
    await page.goto(`/#starting:${NAME}`);
    await terminal.connected();

    const line = page.locator("#starting-attach");
    await expect(line).toBeVisible();
    await expect(line).toHaveCount(1);
    const shown = await rectangleOf(line);
    const frame = await rectangleOf(page.locator("#terminal-frame"));
    expect(shown.bottom).toBeLessThanOrEqual(frame.top);
    const state = page.locator("#control-state");
    if (onPhone) await expect(state).toBeHidden();
    else {
      const bar = await rectangleOf(page.locator("#control-bar"));
      expect(shown.top).toBeGreaterThanOrEqual(
        (await rectangleOf(state)).bottom,
      );
      expect(shown.left).toBeGreaterThanOrEqual(bar.left);
      expect(shown.right).toBeLessThanOrEqual(bar.right);
      expect(shown.bottom).toBeLessThanOrEqual(bar.bottom);
    }

    const copy = line.locator("#starting-attach-copy");
    await expect(copy).toHaveText("Copy");
    await copy.click();
    await expect(page.locator("html")).toHaveAttribute(
      "data-copied",
      `agent-board attach ${NAME}`,
    );
    await expect(copy).toHaveText("Copied");
  });
}

for (const size of [
  { width: 320, height: 568 },
  { width: 1400, height: 900 },
])
  test(`at ${size.width}x${size.height} the form's hint does not break inside the command`, async ({
    page,
    sessions,
  }) => {
    await scriptStarts(page, { ...BOTH_WAYS, openWindow: false });
    const { sid } = await sessions.add();
    await page.setViewportSize(size);
    await page.goto(`/#${sid}`);
    await openForm(page, size.width < 900 ? "phone" : "desk");

    const command = page.locator("#start-panel .start-window code");
    await expect(command).toHaveText("agent-board attach");
    // The hint is narrowed step by step, so that the end of a line passes through every place in it,
    // whatever the font.
    expect(
      await command.evaluate((code) => {
        const hint = code.parentElement as HTMLElement;
        const narrowest = code.getBoundingClientRect().width;
        const lines = new Set<number>();
        for (let width = hint.clientWidth; width >= narrowest; width -= 4) {
          hint.style.width = `${width}px`;
          lines.add(code.getClientRects().length);
        }
        hint.style.width = "";
        return [...lines];
      }),
      "the lines of the command",
    ).toEqual([1]);
  });

test("the notice of a start stands only with the switch on", async ({
  page,
  sessions,
}, { project }) => {
  await scriptStarts(page, BOTH_WAYS);
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openForm(page, project.name);
  const notice = page.locator("#start-notice");

  await expect(notice).toContainText(NOTICE);
  await windowSwitch(page).uncheck();
  await expect(notice).toHaveCount(0);
  await windowSwitch(page).check();
  await expect(notice).toContainText(NOTICE);
});

test("a start as the setting says sends nothing about a window", async ({
  page,
  sessions,
}, { project }) => {
  const posted = await scriptStarts(page, {
    ...BOTH_WAYS,
    openWindow: false,
  });
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openForm(page, project.name);
  await page.locator("#start-directory").fill(`${HOME}/opening-hours`);
  await page.locator("#start-submit").click();

  await expect(page.locator("#starting-attach")).toBeVisible();
  expect(posted).toHaveLength(1);
  expect(posted[0]).not.toHaveProperty("window");
});
