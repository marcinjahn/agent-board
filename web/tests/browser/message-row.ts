/* The picture button, the field and Send, which look the same wherever the message box stands. */

import type { Locator, Page } from "@playwright/test";

import { rectangleOf } from "./support/geometry";
import { expect } from "./support/test";

export type Place = "overview" | "control";

const THREE_LINES = "Shelf one\nShelf two\nShelf three";

/* The parts are placed on parts of a pixel, and a pixel is what an eye could see. */
const ONE_PX = 1;

export function messageRow(page: Page, place: Place) {
  const box = page.locator(`.message-box[data-place="${place}"]`);
  return {
    box,
    picture: box.locator(".image-add"),
    field: box.locator(".message-text"),
    send: box.locator(".message-send"),
  };
}

export type MessageRow = ReturnType<typeof messageRow>;

/** That the controls have one height with one line, and 8 px between them, and that the buttons stay
 * at the field's lower edge while it grows. Leaves the field empty. */
export async function expectOneRow(
  { picture, field, send }: MessageRow,
  control: number,
) {
  const placed = async () => ({
    picture: await rectangleOf(picture),
    field: await rectangleOf(field),
    send: await rectangleOf(send),
  });
  const expectButtons = ({
    picture,
    field,
    send,
  }: Awaited<ReturnType<typeof placed>>) => {
    for (const button of [picture, send]) {
      expect(button.height, "the height of a button").toBeCloseTo(control, 1);
      expect(button.bottom, "its lower edge").toBeCloseTo(field.bottom, 1);
    }
    expect(field.left - picture.right, "after the picture").toBeCloseTo(8, 1);
    expect(send.left - field.right, "before Send").toBeCloseTo(8, 1);
  };

  await field.fill("");
  const one = await placed();
  expect(one.field.height, "one line").toBeCloseTo(control, 1);
  expectButtons(one);

  await field.fill(THREE_LINES);
  const three = await placed();
  expect(three.field.height, "three lines").toBeCloseTo(control + 2 * 22, 1);
  expectButtons(three);
  await field.fill("");
}

/** That the row ends where `left` and `right` say. */
export async function expectSideEdges(
  { picture, send }: MessageRow,
  { left, right }: { left: number; right: number },
) {
  const first = await rectangleOf(picture);
  const last = await rectangleOf(send);
  expect(
    Math.abs(first.left - left),
    "how far the picture button's left edge is off",
  ).toBeLessThanOrEqual(ONE_PX);
  expect(
    Math.abs(last.right - right),
    "how far the right edge of Send is off",
  ).toBeLessThanOrEqual(ONE_PX);
}

/** What draws a line round a control: a border told from the fill, and shadows that lie inside it or
 * go round it evenly. */
function linesOf(control: Locator) {
  return control.evaluate((element) => {
    const style = getComputedStyle(element);
    const border =
      parseFloat(style.borderTopWidth) === 0 ||
      [style.backgroundColor, "rgba(0, 0, 0, 0)"].includes(style.borderTopColor)
        ? []
        : [`a border in ${style.borderTopColor}`];
    const shadows =
      style.boxShadow === "none" ? [] : style.boxShadow.split(/,(?![^(]*\))/);
    return [
      ...border,
      ...shadows.filter((shadow) => /inset| 0px 0px 0px [1-9]/.test(shadow)),
    ];
  });
}

/** Polled, since a button's colours may still be on their way from one state to the next. */
export async function expectNoLines(control: Locator, when: string) {
  await expect
    .poll(() => linesOf(control), {
      message: `the lines round ${control} ${when}`,
    })
    .toEqual([]);
}

export async function expectNoLinesWhilePressed(page: Page, control: Locator) {
  const { left, top, width, height } = await rectangleOf(control);
  await page.mouse.move(left + width / 2, top + height / 2);
  await expectNoLines(control, "under the pointer");
  await page.mouse.down();
  await expectNoLines(control, "while pressed");
  /* Let go beside it, so that nothing is pressed. */
  await page.mouse.move(left + width / 2, top - 60);
  await page.mouse.up();
}

/** That no control has a line round it at rest, with nothing to send and pressed. */
export async function expectNoLinesInRow(
  page: Page,
  { picture, field, send }: MessageRow,
) {
  await field.fill("");
  await field.blur();
  for (const control of [picture, field, send])
    await expectNoLines(control, "with nothing to send");
  await field.fill("Shelf one");
  await expect(send).not.toHaveAttribute("aria-disabled");
  await field.blur();
  for (const control of [picture, field, send]) {
    await expectNoLines(control, "at rest");
    if (control !== field) await expectNoLinesWhilePressed(page, control);
  }
  await field.fill("");
}

/** That the picture button is a circle and the other two are pills, and all three square with square
 * corners. Leaves the corners round. */
export async function expectShapes(
  page: Page,
  { picture, field, send }: MessageRow,
) {
  const { width, height } = await rectangleOf(picture);
  expect(width, "the picture button's width").toBeCloseTo(height, 1);

  const cornersOf = (control: Locator) =>
    control.evaluate((element) => {
      const style = getComputedStyle(element);
      return [
        style.borderTopLeftRadius,
        style.borderTopRightRadius,
        style.borderBottomRightRadius,
        style.borderBottomLeftRadius,
      ].map(parseFloat);
    });
  const root = page.locator("html");
  for (const control of [picture, field, send])
    for (const corner of await cornersOf(control))
      expect(corner, `a corner of ${control}`).toBeGreaterThanOrEqual(
        height / 2,
      );

  await root.evaluate((html) => html.setAttribute("data-corners", "square"));
  for (const control of [picture, field, send])
    expect(await cornersOf(control), `the corners of ${control}`).toEqual([
      0, 0, 0, 0,
    ]);
  await root.evaluate((html) => html.removeAttribute("data-corners"));
}

export function fillOf(control: Locator): Promise<string> {
  return control.evaluate(
    (element) => getComputedStyle(element).backgroundColor,
  );
}
