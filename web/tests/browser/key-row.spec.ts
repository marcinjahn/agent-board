import type { Locator, Page } from "@playwright/test";

import { openControl, runUntil, terminalShows } from "./control-view";
import { PhoneKeyboard } from "./phone-keyboard";
import { computedColour, drawnColours } from "./support/colours";
import { inkOf, rectangleOf } from "./support/geometry";
import { expect, test, testOnKeptSession } from "./support/test";
import { useWideFont } from "./support/wide-font";

/* Past every settle time of the page, and short of its next reading of a silent connection. */
const SETTLED_MS = 1000;

/* Browsers place a box on parts of a pixel. */
const SLACK = 0.5;

const SCHEMES = ["light", "dark"] as const;

const MESSAGE_FIELD = '.message-box[data-place="control"] .message-text';

type Kind = "letter" | "function";

const OTHER_KIND: Record<Kind, Kind> = {
  letter: "function",
  function: "letter",
};

const ARROWS = [
  ["Left arrow", "D"],
  ["Up arrow", "A"],
  ["Down arrow", "B"],
  ["Right arrow", "C"],
];

test("each key of the row sends its bytes and leaves the focus where it is", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(!isMobile, "a desk has a keyboard and no row of keys");
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  const row = page.locator("#key-row");
  await page.locator('.message-box[data-place="control"] .message-text').tap();

  const press = async (name: string, bytes: string) => {
    const before = terminal.typed();
    await row.getByRole("button", { name, exact: true }).tap();
    await expect
      .poll(() => terminal.typed().slice(before.length), {
        message: `what ${name} sends`,
      })
      .toBe(bytes);
  };

  await press("Escape", "\x1b");
  await press("Shift-Tab", "\x1b[Z");
  for (const [name, letter] of ARROWS) await press(name, `\x1b[${letter}`);
  await press("Enter", "\r");
  await press("Control-C", "\x03");
  await expect(row.getByRole("button")).toHaveCount(8);
  await expect(
    page.locator('.message-box[data-place="control"] .message-text'),
  ).toBeFocused();

  await test.step("the arrows follow the mode a full-screen program asks for", async () => {
    terminal.send("\x1b[?1hFull screen");
    await terminalShows(page, "Full screen");
    for (const [name, letter] of ARROWS) await press(name, `\x1bO${letter}`);
  });

  await test.step("no key can be pressed without a connection", async () => {
    await terminal.close();
    await runUntil(page, "the keys are switched off", () =>
      row.getByRole("button", { name: "Enter", exact: true }).isDisabled(),
    );
  });
});

test("a desk has no row of keys", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(isMobile, "a phone has the row");
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  await expect(
    page.locator('.message-box[data-place="control"]'),
  ).toBeVisible();
  await expect(page.locator("#key-row")).toBeHidden();
});

function keysOf(page: Page, kind?: Kind): Locator {
  const button = page.locator("#key-row").getByRole("button");
  return kind ? button.and(page.locator(`[data-kind="${kind}"]`)) : button;
}

/** Shows the row, beside the lists too, where it is there only while the view has the focus. */
async function openKeys(
  page: Page,
  terminal: Parameters<typeof openControl>[1],
  sid: string,
) {
  await openControl(page, terminal, sid);
  await page.locator(MESSAGE_FIELD).tap();
  await page.clock.runFor(SETTLED_MS);
  await expect(keysOf(page)).toHaveCount(8);
}

function lookOf(key: Locator) {
  return key.evaluate((button) => {
    const own = getComputedStyle(button);
    const face = getComputedStyle(button.querySelector(".key-face")!);
    return {
      button: {
        background: own.backgroundColor,
        borderWidth: own.borderWidth,
        margin: own.margin,
        shadow: own.boxShadow,
        transition: own.transitionDuration,
      },
      ink: own.color,
      face: {
        background: face.backgroundColor,
        border: `${face.borderWidth} ${face.borderStyle} ${face.borderColor}`,
        corners: [
          face.borderTopLeftRadius,
          face.borderTopRightRadius,
          face.borderBottomRightRadius,
          face.borderBottomLeftRadius,
        ],
        shadow: face.boxShadow,
        transition: face.transitionDuration,
      },
    };
  });
}

const lowerEdge = (colour: string) => `${colour} 0px -1px 0px 0px inset`;

/** Opens the on-screen keyboard under the message field, which has the focus. */
async function openKeyboard(page: Page, keyboard: PhoneKeyboard) {
  await keyboard.leaves({ height: 440, top: 0 });
  await page.clock.runFor(SETTLED_MS);
  await expect(page.locator(".wrap")).toHaveAttribute(
    "data-keyboard",
    "session",
  );
}

async function holdPointerOn(page: Page, key: Locator) {
  const { left, top, width, height } = await rectangleOf(key);
  await page.mouse.move(left + width / 2, top + height / 2);
  await page.mouse.down();
}

for (const { width, height, keyWidth } of [
  { width: 360, height: 740, keyWidth: 44 },
  { width: 375, height: 667, keyWidth: 45.875 },
  { width: 744, height: 1133, keyWidth: 92 },
])
  testOnKeptSession.describe(`on a touch screen of ${width} px`, () => {
    testOnKeptSession.use({ viewport: { width, height } });

    testOnKeptSession(
      "the keys are pressed edge to edge and their faces lie 6 px apart",
      async ({ page, isMobile, keptSession: { sid }, terminal }) => {
        testOnKeptSession.skip(!isMobile, "a desk has no row of keys");
        await openKeys(page, terminal, sid);

        const keys = await Promise.all(
          (await keysOf(page).all()).map(async (key) => ({
            button: await rectangleOf(key),
            face: await rectangleOf(key.locator(".key-face")),
          })),
        );
        for (const { button, face } of keys) {
          expect(Math.abs(button.width - keyWidth)).toBeLessThanOrEqual(0.1);
          expect(button.height).toBeGreaterThanOrEqual(43.99);
          expect(face.height).toBeCloseTo(button.height, 1);
        }
        for (const [index, { button, face }] of keys.slice(1).entries()) {
          const before = keys[index];
          expect(button.left).toBeCloseTo(before.button.right, 1);
          expect(face.left - before.face.right).toBeCloseTo(6, 1);
        }
      },
    );
  });

for (const { width, height, aboveKeyboard } of [
  { width: 375, height: 667, aboveKeyboard: 400 },
  { width: 1133, height: 744, aboveKeyboard: 400 },
])
  testOnKeptSession.describe(`above a keyboard at ${width}x${height}`, () => {
    testOnKeptSession.use({ viewport: { width, height } });

    testOnKeptSession(
      "the keyboard's ground runs beside and under the inputs without a seam",
      async ({ page, isMobile, keptSession: { sid }, terminal }) => {
        testOnKeptSession.skip(!isMobile, "a desk has no on-screen keyboard");
        const keyboard = await PhoneKeyboard.of(page);
        await openKeys(page, terminal, sid);
        await keyboard.leaves({ height: aboveKeyboard, top: 0 });
        await page.clock.runFor(SETTLED_MS);

        const { left, top, right } = await rectangleOf(
          page.locator(".control-input"),
        );
        expect(right, "the inputs' right edge").toBeCloseTo(width, 0);
        const keys = await rectangleOf(page.locator("#key-row"));
        const ground = [await computedColour(page, "var(--keyboard-ground)")];
        const tall = { y: top + 1, height: aboveKeyboard - top - 1 };
        for (const [where, clip] of Object.entries({
          "at the left edge": { ...tall, x: left, width: 3 },
          "at the right edge": { ...tall, x: right - 3, width: 3 },
          "under the keys": {
            x: left,
            y: Math.ceil(keys.bottom),
            width: right - left,
            height: aboveKeyboard - Math.ceil(keys.bottom),
          },
        }))
          expect(await drawnColours(page, clip), where).toEqual(ground);
      },
    );
  });

testOnKeptSession.describe("the look of the keys", () => {
  testOnKeptSession.use({ viewport: { width: 360, height: 740 } });

  testOnKeptSession.beforeEach(({ isMobile }) => {
    testOnKeptSession.skip(!isMobile, "a desk has no row of keys");
  });

  testOnKeptSession(
    "a key is a face with four equal corners and one line at its lower edge",
    async ({ page, keptSession: { sid }, terminal }) => {
      await openKeys(page, terminal, sid);
      const shade = await computedColour(page, "var(--key-shade)");

      const expectFaces = async (corner: string) => {
        for (const key of await keysOf(page).all()) {
          const { button, face } = await lookOf(key);
          expect(button).toEqual({
            background: "rgba(0, 0, 0, 0)",
            borderWidth: "0px",
            margin: "0px",
            shadow: "none",
            transition: "0s",
          });
          expect(face.corners).toEqual(Array(4).fill(corner));
          expect(face.shadow).toBe(lowerEdge(shade));
        }
      };
      await expectFaces("6px");

      await page
        .locator("html")
        .evaluate((root) => root.setAttribute("data-corners", "square"));
      await expectFaces("0px");
    },
  );

  testOnKeptSession(
    "the keys have the colours of the keyboard while it is open, and those of the page otherwise",
    async ({ page, keptSession: { sid }, terminal }) => {
      const keyboard = await PhoneKeyboard.of(page);
      await openKeys(page, terminal, sid);
      const inputs = page.locator(".control-input");
      const groundOf = () =>
        inputs.evaluate((element) => getComputedStyle(element).backgroundColor);

      const expectColours = async (look: "key" | "keyboard") => {
        const shade = await computedColour(page, `var(--${look}-shade)`);
        const ink = await computedColour(page, `var(--${look}-ink)`);
        const faces = {
          letter: await computedColour(page, `var(--${look}-letter)`),
          function: await computedColour(page, `var(--${look}-function)`),
        };
        expect(faces.letter).not.toBe(faces.function);
        for (const kind of ["letter", "function"] as const) {
          const keys = keysOf(page, kind);
          await expect(keys).toHaveCount(4);
          for (const key of await keys.all()) {
            const seen = await lookOf(key);
            expect(seen.ink).toBe(ink);
            expect(seen.face.background).toBe(faces[kind]);
            expect(seen.face.shadow).toBe(lowerEdge(shade));
          }
        }
      };

      for (const colorScheme of SCHEMES)
        await testOnKeptSession.step(colorScheme, async () => {
          await page.emulateMedia({ colorScheme });
          const keyboardGround = await computedColour(
            page,
            "var(--keyboard-ground)",
          );
          await expectColours("key");
          expect(await groundOf()).toBe(
            await computedColour(page, "var(--bg)"),
          );

          await keyboard.leaves({ height: 440, top: 0 });
          await page.clock.runFor(SETTLED_MS);
          await expect(page.locator(".wrap")).toHaveAttribute(
            "data-keyboard",
            "session",
          );
          await expectColours("keyboard");
          expect(await groundOf()).toBe(keyboardGround);
          const { left, right } = await rectangleOf(inputs);
          expect(left).toBeLessThanOrEqual(SLACK);
          expect(right).toBeGreaterThanOrEqual(360 - SLACK);
          const { bottom } = await keyboard.inVisibleArea(inputs);
          expect(bottom).toBeGreaterThanOrEqual(440 - SLACK);

          await keyboard.closes();
          await page.clock.runFor(SETTLED_MS);
          await expect(page.locator(".wrap")).not.toHaveAttribute(
            "data-keyboard",
          );
        });
    },
  );

  testOnKeptSession(
    "a pressed key takes a shade of its own at once, and that of the other kind while the keyboard is open",
    async ({ page, keptSession: { sid }, terminal }) => {
      const keyboard = await PhoneKeyboard.of(page);
      await openKeys(page, terminal, sid);

      const expectPressed = async (pressedColour: (kind: Kind) => string) => {
        for (const kind of ["letter", "function"] as const) {
          const key = keysOf(page, kind).first();
          const rest = await lookOf(key);
          expect(rest.face.transition).toBe("0s");

          await holdPointerOn(page, key);
          const pressed = await lookOf(key);
          await page.mouse.up();

          expect(pressed.face.background).not.toBe(rest.face.background);
          expect(pressed.face).toEqual({
            ...rest.face,
            background: await computedColour(page, pressedColour(kind)),
          });
          expect(pressed.button).toEqual(rest.button);
        }
      };

      for (const colorScheme of SCHEMES)
        await testOnKeptSession.step(colorScheme, async () => {
          await page.emulateMedia({ colorScheme });
          await expectPressed(() => "var(--key-pressed)");

          await openKeyboard(page, keyboard);
          await expectPressed((kind) => `var(--keyboard-${OTHER_KIND[kind]})`);

          await keyboard.closes();
          await page.clock.runFor(SETTLED_MS);
          await expect(page.locator(".wrap")).not.toHaveAttribute(
            "data-keyboard",
          );
        });
    },
  );

  for (const { where, keyboardOpen, inkOff } of [
    { where: "", keyboardOpen: false, inkOff: "var(--key-ink-off)" },
    {
      where: " while the keyboard is open",
      keyboardOpen: true,
      inkOff: "var(--keyboard-label-off)",
    },
  ])
    testOnKeptSession(
      `a key that cannot be pressed keeps its face and has a dimmed label${where}`,
      async ({ page, keptSession: { sid }, terminal }) => {
        const keyboard = await PhoneKeyboard.of(page);
        await openKeys(page, terminal, sid);
        if (keyboardOpen) await openKeyboard(page, keyboard);
        const placeholderColour = () =>
          page
            .locator(MESSAGE_FIELD)
            .evaluate(
              (field) => getComputedStyle(field, "::placeholder").color,
            );
        const kinds = ["letter", "function"] as const;
        const atRest = await Promise.all(
          kinds.map((kind) => lookOf(keysOf(page, kind).first())),
        );
        await terminal.close();
        await runUntil(page, "the keys are switched off", () =>
          keysOf(page).first().isDisabled(),
        );

        for (const [index, kind] of kinds.entries()) {
          const key = keysOf(page, kind).first();
          const off = await lookOf(key);
          expect(off.face.background).toBe(atRest[index].face.background);
          expect(off.face.corners).toEqual(atRest[index].face.corners);
          expect(off.face.shadow).toBe(atRest[index].face.shadow);
          expect(off.ink).toBe(await computedColour(page, inkOff));
          expect(off.ink).not.toBe(atRest[index].ink);

          await holdPointerOn(page, key);
          expect(await lookOf(key)).toEqual(off);
          await page.mouse.up();
        }
        if (keyboardOpen)
          expect(await placeholderColour()).toBe(
            await computedColour(page, "var(--keyboard-ink-off)"),
          );
      },
    );

  testOnKeptSession(
    "the arrow on each arrow key is in the middle of its face, also in a wide font",
    async ({ page, keptSession: { sid }, terminal }) => {
      await openKeys(page, terminal, sid);

      const expectCentred = async () => {
        const arrows = keysOf(page, "letter");
        await expect(arrows).toHaveCount(4);
        for (const key of await arrows.all()) {
          await expect(key).toHaveText("");
          const face = await rectangleOf(key.locator(".key-face"));
          const drawn = await rectangleOf(key.locator(".key-face path"));
          expect(
            Math.abs(drawn.left + drawn.right - face.left - face.right) / 2,
            `how far the arrow of ${key} is off the middle across`,
          ).toBeLessThanOrEqual(SLACK);
          expect(
            Math.abs(drawn.top + drawn.bottom - face.top - face.bottom) / 2,
            `how far the arrow of ${key} is off the middle down`,
          ).toBeLessThanOrEqual(SLACK);
        }
      };

      await expectCentred();
      await useWideFont(page);
      await page.clock.runFor(SETTLED_MS);
      await expectCentred();
    },
  );

  testOnKeptSession(
    "the words on the keys are whole in a wide font",
    async ({ page, keptSession: { sid }, terminal }) => {
      await openKeys(page, terminal, sid);
      await useWideFont(page);
      await page.clock.runFor(SETTLED_MS);

      const words = keysOf(page, "function");
      await expect(words).toHaveCount(4);
      for (const key of await words.all()) {
        const size = await key
          .locator(".key-face")
          .evaluate((face) => parseFloat(getComputedStyle(face).fontSize));
        expect(size).toBeGreaterThanOrEqual(12);
        expect(
          (await inkOf(key, key.locator(".key-face"))).cutOff,
          `how far the label of ${key} reaches out of its face`,
        ).toBeLessThanOrEqual(SLACK);
      }
    },
  );

  testOnKeptSession(
    "forced colours draw a border round each face",
    async ({ page, keptSession: { sid }, terminal }) => {
      await page.emulateMedia({ forcedColors: "active" });
      await openKeys(page, terminal, sid);
      const expectBorders = async (colour: string) => {
        const border = `1px solid ${await computedColour(page, colour)}`;
        for (const key of await keysOf(page).all())
          expect((await lookOf(key)).face.border).toBe(border);
      };
      await expectBorders("ButtonText");

      await terminal.close();
      await runUntil(page, "the keys are switched off", () =>
        keysOf(page).first().isDisabled(),
      );
      await expectBorders("GrayText");
    },
  );
});
