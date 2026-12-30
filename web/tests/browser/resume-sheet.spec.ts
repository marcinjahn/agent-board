import type { Page } from "@playwright/test";

import type { SessionControls, SessionLocation } from "../../src/payloads";
import { BoardReplies, changeSession } from "./board-replies";
import { menuButton, openSessionMenu, sessionMenu } from "./navigation";
import { shelves } from "./overview";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";
import type { TestSessions } from "./support/test";
import { useWideFont } from "./support/wide-font";

const DIRECTORY =
  "/home/reader/municipal-library/opening-hours-and-holiday-closures-of-every-branch";

type Stubs = {
  locations?: SessionLocation[];
  location?: SessionLocation;
  cageModes?: string[];
  refusal?: { status: number; json: object };
  /** What the server says beside what an older one does. */
  offer?: object;
};

/** An ended session that can be resumed, and a server that only notes what it is asked to start. */
async function endedSession(
  page: Page,
  sessions: TestSessions,
  {
    locations = ["host", "cage"],
    location = "host",
    cageModes = ["auto", "plan"],
    refusal,
    offer,
  }: Stubs = {},
) {
  const posted: unknown[] = [];
  const replies = await BoardReplies.of(page);
  const { sid } = await sessions.add({ items: shelves(1) });
  replies.change((reply) =>
    changeSession(reply, sid, { live: false, controllable: false }),
  );
  const controls: SessionControls = {
    pausable: false,
    why: "not_live",
    resumable: true,
    directory: DIRECTORY,
    location,
    locations,
  };
  await page.route(/\/api\/session-controls(\?|$)/, (route) =>
    route.fulfill({ json: { sessions: { [sid]: controls } } }),
  );
  await page.route(/\/api\/start$/, (route) =>
    route.fulfill({
      json: {
        available: true,
        reason: null,
        startNotice: null,
        home: "/home/reader",
        recentDirectories: [],
        cageModes,
        defaultCageMode: "auto",
        ...offer,
      },
    }),
  );
  await page.route(/\/api\/sessions\/[^/]+\/resumed-start$/, (route) => {
    posted.push(route.request().postDataJSON());
    return route.fulfill(refusal ?? { json: { name: "opening-hours-1" } });
  });
  await page.goto(`/#${sid}`);
  return { sid, posted };
}

const sheet = (page: Page) => page.locator("#resume-sheet");
const choice = (page: Page, name: "location" | "mode", value: string) =>
  sheet(page).locator(`input[name="resume-${name}"][value="${value}"]`);
const resume = (page: Page) =>
  sheet(page).getByRole("button", { name: "Resume", exact: true });

async function openSheet(page: Page): Promise<void> {
  await openSessionMenu(page);
  await sessionMenu(page)
    .getByRole("button", { name: "Resume in…", exact: true })
    .click();
  await expect(sheet(page)).toBeVisible();
  await expect(sessionMenu(page)).toBeHidden();
}

test("the location the session ran in is chosen and marked, and a cage brings its modes", async ({
  page,
  sessions,
}) => {
  await endedSession(page, sessions);
  await openSheet(page);

  await expect(choice(page, "location", "host")).toBeChecked();
  await expect(choice(page, "location", "host")).toBeFocused();
  await expect(sheet(page).locator(".segment-note")).toHaveText("as it was");
  await expect(sheet(page).locator(".resume-directory")).toHaveText(DIRECTORY);
  await expect(sheet(page).getByText("Cage mode")).toBeHidden();

  await choice(page, "location", "cage").check();
  await expect(sheet(page).getByText("Cage mode")).toBeVisible();
  await expect(choice(page, "mode", "auto")).toBeChecked();
});

/** Where a segment is, with the lines of its text: the value and, where there is one, the note. */
const segmentOf = (page: Page, name: "location" | "mode", value: string) =>
  choice(page, name, value).evaluate((input) => {
    const { left, right, top, bottom } = input.getBoundingClientRect();
    const segment = input.closest("label")!;
    const texts = document.createTreeWalker(segment, NodeFilter.SHOW_TEXT);
    const lines = [];
    while (texts.nextNode()) {
      const text = texts.currentNode;
      if (!text.textContent!.trim()) continue;
      const range = document.createRange();
      range.selectNodeContents(text);
      for (const line of range.getClientRects())
        lines.push({
          left: line.left,
          right: line.right,
          top: line.top,
          bottom: line.bottom,
          weight: getComputedStyle(text.parentElement!).fontWeight,
        });
    }
    return { left, right, top, bottom, lines };
  });

test("the note stands centred under its location, and both locations are equally high", async ({
  page,
  sessions,
}) => {
  await endedSession(page, sessions);
  await openSheet(page);
  const middle = ({ left, right }: { left: number; right: number }) =>
    (left + right) / 2;

  for (const chosen of ["host", "cage"]) {
    await choice(page, "location", chosen).check();
    const host = await segmentOf(page, "location", "host");
    const cage = await segmentOf(page, "location", "cage");
    expect(host.lines).toHaveLength(2);
    expect(cage.lines).toHaveLength(1);
    const [word, note] = host.lines;
    expect(Math.abs(middle(word) - middle(note))).toBeLessThanOrEqual(1);
    expect(note.top).toBeGreaterThanOrEqual(word.bottom - 1);
    expect(note.weight).toBe("400");

    expect(host.top).toBeCloseTo(cage.top, 0);
    expect(host.bottom).toBeCloseTo(cage.bottom, 0);
    for (const segment of [host, cage])
      for (const line of segment.lines) {
        expect(Math.abs(middle(line) - middle(segment))).toBeLessThanOrEqual(1);
        expect(line.top - segment.top).toBeGreaterThanOrEqual(4);
        expect(segment.bottom - line.bottom).toBeGreaterThanOrEqual(4);
        expect(line.left - segment.left).toBeGreaterThanOrEqual(4);
        expect(segment.right - line.right).toBeGreaterThanOrEqual(4);
      }
  }
});

const CAGE_MODES = [
  "auto",
  "default",
  "accept-edits",
  "plan",
  "dont-ask",
  "bypass",
];

for (const [width, height] of [
  [1400, 900],
  [1133, 744],
  [744, 1133],
])
  test(
    `at ${width}x${height} all cage modes stand in one row`,
    { tag: "@any-size" },
    async ({ page, sessions }) => {
      await page.setViewportSize({ width, height });
      await endedSession(page, sessions, { cageModes: CAGE_MODES });
      await openSheet(page);
      await choice(page, "location", "cage").check();

      const expectOneRow = async (font: string) => {
        const segments = [];
        for (const mode of CAGE_MODES)
          segments.push(await segmentOf(page, "mode", mode));
        for (const [index, { top, left, right, lines }] of segments.entries()) {
          const mode = `${CAGE_MODES[index]}, ${font}`;
          expect(top, mode).toBeCloseTo(segments[0].top, 0);
          expect(lines, mode).toHaveLength(1);
          expect(lines[0].left, mode).toBeGreaterThanOrEqual(left + 4);
          expect(lines[0].right, mode).toBeLessThanOrEqual(right - 4);
        }
        const form = await rectangleOf(sheet(page).locator(".resume-form"));
        expect(segments.at(-1)!.right, font).toBeLessThanOrEqual(
          form.right + 1,
        );
      };
      await expectOneRow("in the page's own font");
      await useWideFont(page);
      await expectOneRow("in a wide font");
    },
  );

test("with one location a line stands in place of the choice", async ({
  page,
  sessions,
}) => {
  await endedSession(page, sessions, {
    locations: ["cage"],
    location: "cage",
  });
  await openSheet(page);

  await expect(
    sheet(page).getByText("Runs in a cage, as it was"),
  ).toBeVisible();
  await expect(
    sheet(page).locator('input[name="resume-location"]'),
  ).toHaveCount(0);
  await expect(choice(page, "mode", "auto")).toBeChecked();
});

for (const [place, body] of [
  ["host", { location: "host" }],
  ["cage", { location: "cage", mode: "plan" }],
] as const)
  test(`a resume on the ${place} is sent once, and the sheet closes`, async ({
    page,
    sessions,
  }) => {
    const { posted } = await endedSession(page, sessions);
    await openSheet(page);
    if (place === "cage") {
      await choice(page, "location", "cage").check();
      await choice(page, "mode", "plan").check();
    }

    await resume(page).dblclick();

    await expect(sheet(page)).toBeHidden();
    expect(posted).toEqual([body]);
  });

test("a refusal stays in the open sheet with the choices", async ({
  page,
  sessions,
}) => {
  await endedSession(page, sessions, {
    refusal: { status: 503, json: { error: "no room" } },
  });
  await openSheet(page);
  await choice(page, "location", "cage").check();

  await resume(page).click();

  await expect(sheet(page).getByRole("alert")).toHaveText(
    "Could not be resumed: no room",
  );
  await expect(choice(page, "location", "cage")).toBeChecked();
  await expect(resume(page)).toBeEnabled();
});

test("Escape and going back close the sheet and keep the session", async ({
  page,
  sessions,
}) => {
  const { sid } = await endedSession(page, sessions);

  await openSheet(page);
  await page.keyboard.press("Escape");
  await expect(sheet(page)).toBeHidden();
  await expect(menuButton(page)).toBeFocused();

  await openSheet(page);
  await page.goBack();
  await expect(sheet(page)).toBeHidden();
  await expect(sessionMenu(page)).toBeHidden();
  expect(new URL(page.url()).hash).toBe(`#${sid}`);
});

test("at 320 px in a wide font every control is whole and large enough", async ({
  page,
  isMobile,
  sessions,
}) => {
  await page.setViewportSize({ width: 320, height: 568 });
  await endedSession(page, sessions);
  await useWideFont(page);
  await openSheet(page);
  await choice(page, "location", "cage").check();

  const controls = sheet(page).locator("input, button");
  for (const control of await controls.all()) {
    await control.scrollIntoViewIfNeeded();
    const { left, right, top, bottom, height } = await rectangleOf(control);
    expect(left).toBeGreaterThanOrEqual(0);
    expect(right).toBeLessThanOrEqual(320);
    expect(top).toBeGreaterThanOrEqual(0);
    expect(bottom).toBeLessThanOrEqual(568);
    if (isMobile) expect(height).toBeGreaterThanOrEqual(44);
  }
  const overflowing = await sheet(page)
    .locator("*")
    .evaluateAll((elements) =>
      elements
        .filter(
          (element) =>
            element.clientWidth > 0 &&
            element.scrollWidth > element.clientWidth + 1,
        )
        .map((element) => element.outerHTML.slice(0, 80)),
    );
  expect(overflowing).toEqual([]);
});

/** A host with no desktop, under a setting that opens a window. */
const NO_DESKTOP = {
  available: false,
  reason: "there is no desktop",
  openWindow: true,
  withoutWindow: { available: true, reason: null },
};
const windowSwitch = (page: Page) => sheet(page).locator("#resume-window");

test("a server that knows no start without a window gets no switch in the sheet", async ({
  page,
  sessions,
}) => {
  await endedSession(page, sessions);
  await openSheet(page);

  await expect(resume(page)).toBeEnabled();
  await expect(windowSwitch(page)).toHaveCount(0);
});

test("a host with no desktop resumes with the switch off, and says why not with it on", async ({
  page,
  sessions,
}) => {
  const { posted } = await endedSession(page, sessions, { offer: NO_DESKTOP });
  await openSheet(page);
  const reason = "Sessions cannot be started right now: there is no desktop";
  const words = sheet(page).getByText("The session runs without a window.");

  await expect(windowSwitch(page)).toBeChecked();
  await expect(resume(page)).toBeDisabled();
  await expect(sheet(page)).toContainText(reason);

  await windowSwitch(page).uncheck();
  await expect(resume(page)).toBeEnabled();
  await expect(sheet(page)).not.toContainText(reason);
  await expect(words).toHaveText(
    "The session runs without a window. Use it from the board, or join it later with agent-board attach.",
  );

  await page.keyboard.press("Escape");
  await expect(sheet(page)).toBeHidden();
  await openSheet(page);
  await expect(windowSwitch(page)).toBeChecked();

  await windowSwitch(page).uncheck();
  await resume(page).click();
  await expect
    .poll(() => posted)
    .toEqual([{ location: "host", window: false }]);
});

for (const size of [
  { width: 320, height: 568 },
  { width: 1400, height: 900 },
])
  test(`at ${size.width}x${size.height} the sheet's hint does not break inside the command`, async ({
    page,
    sessions,
  }) => {
    await page.setViewportSize(size);
    await endedSession(page, sessions, {
      offer: { ...NO_DESKTOP, openWindow: false },
    });
    await openSheet(page);

    const command = sheet(page).locator(".start-window code");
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

test("the switch opens off under that setting, and a resumed start left so says nothing of a window", async ({
  page,
  sessions,
}) => {
  const { posted } = await endedSession(page, sessions, {
    offer: { ...NO_DESKTOP, openWindow: false },
  });
  await openSheet(page);

  await expect(windowSwitch(page)).not.toBeChecked();
  await resume(page).click();
  await expect.poll(() => posted).toEqual([{ location: "host" }]);
});

test("the one-press Resume says nothing of a window", async ({
  page,
  sessions,
}) => {
  const { posted } = await endedSession(page, sessions, {
    offer: { ...NO_DESKTOP, openWindow: false },
  });
  await openSessionMenu(page);
  await sessionMenu(page)
    .getByRole("button", { name: "Resume", exact: true })
    .click();

  await expect.poll(() => posted).toHaveLength(1);
  expect(posted[0]).not.toHaveProperty("window");
});
