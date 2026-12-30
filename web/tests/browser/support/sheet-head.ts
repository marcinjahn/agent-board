import type { Locator } from "@playwright/test";

import { rectangleOf, scrollOf } from "./geometry";
import { expect } from "./test";

/** The kind, the name of the item with its copy mark, and "Close" stand side by side in one row, and
 * of them only the name is cut. */
export async function expectHeadInOneRow(sheet: Locator): Promise<void> {
  const head = sheet.locator(".pane-head");
  const close = head.getByRole("button", { name: "Close", exact: true });
  const name = head.locator(".idc-text");
  const copyMark = head.locator(".idc > .icon");
  for (const whole of [close, copyMark])
    await expect(whole).toBeInViewport({ ratio: 1 });

  const box = await rectangleOf(head);
  const padding = await head.evaluate((element) => {
    const { paddingTop, paddingBottom } = getComputedStyle(element);
    return parseFloat(paddingTop) + parseFloat(paddingBottom);
  });
  const closeBox = await rectangleOf(close);
  expect(closeBox.height).toBeGreaterThanOrEqual(44);
  expect(box.height).toBeLessThanOrEqual(closeBox.height + padding + 0.5);

  let end = box.left;
  for (const part of [head.locator(".sheet-kind"), name, copyMark, close]) {
    const { left, right, width } = await rectangleOf(part);
    expect(width).toBeGreaterThan(0);
    expect(left).toBeGreaterThanOrEqual(end - 0.5);
    end = right;
  }
  expect(end).toBeLessThanOrEqual(box.right + 0.5);

  const kind = await scrollOf(head.locator(".sheet-kind"));
  expect(kind.width).toBeLessThanOrEqual(kind.visibleWidth);
  const said = await scrollOf(name);
  expect(said.width, "the name is cut").toBeGreaterThan(said.visibleWidth);
}
