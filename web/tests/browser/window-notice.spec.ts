import { BoardReplies, changeSession } from "./board-replies";
import { rowOf } from "./overview";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

const NOTICE = "This session was started without monitors.";

test("what a start has to say stands under the items of its session until it is dismissed", async ({
  page,
  sessions,
}, testInfo) => {
  const [started, other] = await sessions.addAll([
    { items: { "shelf-codes": { kind: "action", title: "Apply the codes" } } },
    {
      items: {
        "loan-period": { kind: "decision", title: "How long is a loan?" },
      },
    },
  ]);
  await page.clock.install();
  const replies = await BoardReplies.of(page);
  replies.change((reply) =>
    changeSession(reply, started.sid, { windowNotice: NOTICE }),
  );
  /* A seeded session has no start behind it, so the server has nothing to dismiss. */
  await page.route("**/api/sessions/*/window-notice", (route) => {
    replies.change(() => {});
    return route.fulfill({ json: {} });
  });
  const line = page.locator(".window-notice");
  const dismiss = page.getByRole("button", { name: /^Dismiss the notice/ });

  await page.goto(`/#${other.sid}`);
  await expect(rowOf(page, "loan-period")).toBeVisible();
  await expect(line).toHaveCount(0);

  await page.goto(`/#${started.sid}`);
  await expect(line).toContainText(NOTICE);
  const { bottom } = await rectangleOf(rowOf(page, "shelf-codes"));
  expect((await rectangleOf(line)).top).toBeGreaterThanOrEqual(bottom);
  if (testInfo.project.name === "phone")
    expect((await rectangleOf(dismiss)).height).toBeGreaterThanOrEqual(44);

  const posted = page.waitForRequest("**/api/sessions/*/window-notice");
  await dismiss.click();
  expect((await posted).postDataJSON()).toEqual({ dismissed: true });
  await expect(line).toHaveCount(0);

  await replies.read();
  await expect(rowOf(page, "shelf-codes")).toBeVisible();
  await expect(line).toHaveCount(0);
});
