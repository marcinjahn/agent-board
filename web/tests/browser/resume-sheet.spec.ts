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
  refusal?: { status: number; json: object };
};

/** An ended session that can be resumed, and a server that only notes what it is asked to start. */
async function endedSession(
  page: Page,
  sessions: TestSessions,
  { locations = ["host", "cage"], location = "host", refusal }: Stubs = {},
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
        cageModes: ["auto", "plan"],
        defaultCageMode: "auto",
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
