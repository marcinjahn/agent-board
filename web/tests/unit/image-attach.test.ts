import assert from "node:assert";
import { test } from "vitest";

import xterm from "@xterm/xterm/lib/xterm.js";
import {
  readPrompt,
  isUnconfirmed,
  takesImage,
  labelShown,
  labelHolds,
  isReport,
  SENTENCES,
  uploadingSentence,
  stoppedSendSentence,
  handedOver,
  destination,
  imageType,
  fits,
  sendForm,
  drawnSize,
  ImageIntake,
  PendingImages,
  PasteKey,
  ImageLine,
} from "../../src/rules/image-attach.ts";
import type {
  Clock,
  Composing,
  Done,
  ImageLimits,
  ImageSource,
  LinePage,
  PromptReading,
  Readiness,
  ScreenBuffer,
  TerminalKey,
  Timer,
} from "../../src/rules/image-attach.ts";
import { Follower } from "../../src/rules/terminal-size.ts";
import type { Size, SizeFact } from "../../src/rules/terminal-size.ts";
import screens from "../fixtures/prompt-screens.json";

const { Terminal } = xterm;

type Screen = { cols: number; cursor: number[]; rows: string[]; shaded: number[] };
type ScreenParts = { above: string[]; prompt: string[]; below: string[]; list: string[] };

/* The emulator's buffer showing `screen`, whose characters are all one cell wide. */
function bufferOf(screen: Screen): ScreenBuffer {
  return {
    baseY: 0,
    length: screen.rows.length,
    cursorX: screen.cursor[0],
    cursorY: screen.cursor[1],
    getLine: function (y: number) {
      if (y < 0 || y >= screen.rows.length) return undefined;
      const text = screen.rows[y].padEnd(screen.cols);
      return {
        translateToString: function (trimRight?: boolean, start?: number, end?: number) {
          const part = text.slice(start, end);
          return trimRight ? part.trimEnd() : part;
        },
        getCell: function (x: number) {
          if (x < 0 || x >= screen.cols) return undefined;
          return {
            isBgDefault: function () {
              return !screen.shaded.includes(y);
            },
          };
        },
      };
    },
  };
}

function read(screen: Screen): PromptReading {
  return readPrompt(bufferOf(screen));
}

/* The reading of a real emulator that was given `data`. */
async function readTerminal(data: string, options?: ConstructorParameters<typeof Terminal>[0]) {
  const term = new Terminal({ allowProposedApi: true, cols: 40, rows: 5, ...options });
  await new Promise<void>(function (resolve) {
    term.write(data, resolve);
  });
  return readPrompt(term.buffer.active);
}

test("the fixtures hold every case", function () {
  assert.strictEqual(screens.label.length, 48);
  assert.strictEqual(screens.secondLook.length, 6);
  assert.strictEqual(screens.prompts.length, 56);
});

for (const screen of screens.label) {
  test("label: " + screen.name, function () {
    const before = read(screen.before);
    assert.strictEqual(takesImage(before), screen.expect.prompt);
    assert.strictEqual(
      labelShown(before, read(screen.after)),
      screen.expect.shown,
    );
  });
}

for (const screen of screens.secondLook) {
  test("second look: " + screen.name, function () {
    assert.strictEqual(
      labelHolds(read(screen.label), read(screen.now)),
      screen.holds,
    );
  });
}

for (const screen of screens.prompts) {
  test("prompt: " + screen.name, function () {
    const { text, blank, inList, questionOutOfView, tooLow } = read(screen.screen);
    assert.deepStrictEqual(
      { text, blank, inList, questionOutOfView, tooLow },
      { questionOutOfView: false, tooLow: false, ...screen.expect },
    );
  });
}

/* A subagent's view with the focus on the subagent's row of the agent list, or the same screen with
   other parts. */
function listScreen(parts?: Partial<ScreenParts>): Screen {
  const { above, prompt, below, list } = {
    above: ["● done", "", "──────── wait calmly ─"],
    prompt: ["❯ look"],
    below: ["────────", "  ↑/↓ to select", ""],
    list: ["  ◯ main ", "❯ ● waiter  wait calmly"],
    ...parts,
  };
  const rows = [...above, ...prompt, ...below, ...list];
  return { cols: 80, cursor: [0, rows.length - 1], rows: rows, shaded: [] };
}

test("the prompt above a focused agent list is read whole", function () {
  assert.deepStrictEqual(read(listScreen({ prompt: ["❯ look at", "", "  this [Image #1]"] })), {
    text: "❯lookatthis[Image#1]",
    rows: ["❯lookat", "", "this[Image#1]"],
    hiddenRows: 0,
    questionOutOfView: false,
    tooLow: false,
    blank: false,
    plain: true,
    underEcho: false,
    inList: true,
  });
});

for (const [name, parts] of [
  ["without main first", { list: ["  ◯ helper", "❯ ● waiter"] }],
  ["with two subagents", { list: ["  ◯ main", "  ◯ helper", "❯ ● waiter"] }],
  ["with two marks of the focus", { list: ["❯ ◯ main", "❯ ● waiter"] }],
  ["without a blank row above it", { below: ["────────", "  ↑/↓ to select"] }],
  ["under a prompt with no upper rule", { above: ["● done", "", ""] }],
] satisfies [string, Partial<ScreenParts>][]) {
  test("no prompt is read above an agent list " + name, function () {
    const reading = read(listScreen(parts));
    assert.strictEqual(reading.blank, true);
    assert.strictEqual(reading.inList, false);
  });
}

test("with the cursor off the focused row of the agent list there is no prompt", function () {
  const screen = listScreen();
  screen.cursor = [0, screen.rows.length - 2];
  const reading = read(screen);
  assert.strictEqual(reading.blank, true);
  assert.strictEqual(reading.inList, false);
});

test("the placeholder of a subagent's prompt is no text, unless more follows it", function () {
  assert.strictEqual(read(listScreen({ prompt: ["❯ Message @waiter…"] })).text, "❯");
  assert.strictEqual(
    read(listScreen({ prompt: ["❯ Message @waiter… now"] })).text,
    "❯Message@waiter…now",
  );
});

test("a label shows when the focus moves from the agent list to the prompt", function () {
  const before = read(listScreen());
  const screen = listScreen({
    prompt: ["❯ look [Image #1] "],
    list: ["  ◯ main ", "  ● waiter  wait calmly"],
  });
  screen.cursor = [17, 3];
  const now = read(screen);
  assert.strictEqual(before.inList, true);
  assert.strictEqual(now.inList, false);
  assert.strictEqual(labelShown(before, now), true);
});

test("the agent list is found below the scrollback", async function () {
  const rows = listScreen().rows.join("\r\n");
  const reading = await readTerminal("line\r\n".repeat(12) + rows + "\r", { rows: 12 });
  assert.strictEqual(reading.text, "❯look");
  assert.strictEqual(reading.inList, true);
});

test("a label is not new when the prompt no longer starts with what it held", function () {
  const before = read({ cols: 80, cursor: [6, 0], rows: ["❯ look"], shaded: [] });
  const now = read({ cols: 80, cursor: [17, 0], rows: ["❯ read [Image #1]"], shaded: [] });
  assert.strictEqual(labelShown(before, now), false);
});

test("a label above an empty row with the cursor in it has not shown at the cursor", function () {
  const before = read({ cols: 80, cursor: [2, 0], rows: ["❯ "], shaded: [] });
  const now = read({ cols: 80, cursor: [2, 1], rows: ["❯ [Image #1]", "  "], shaded: [] });
  assert.strictEqual(labelShown(before, now), false);
});

test("with the cursor at column 0 there is no prompt", function () {
  const reading = read({
    cols: 80,
    cursor: [0, 0],
    rows: ["❯ [Image #1]"],
    shaded: [],
  });
  assert.deepStrictEqual(reading, {
    text: "",
    rows: [""],
    hiddenRows: 0,
    questionOutOfView: false,
    tooLow: false,
    blank: true,
    plain: false,
    underEcho: false,
    inList: false,
  });
});

test("an empty buffer holds no prompt", function () {
  const reading = read({ cols: 80, cursor: [2, 1], rows: [], shaded: [] });
  assert.deepStrictEqual(reading, {
    text: "",
    rows: ["", ""],
    hiddenRows: 0,
    questionOutOfView: false,
    tooLow: false,
    blank: true,
    plain: false,
    underEcho: false,
    inList: false,
  });
});

test("wide characters before the cursor are read up to the cursor and no further", async function () {
  const before = await readTerminal("❯ 日本");
  assert.deepStrictEqual(before, {
    text: "❯日本",
    rows: ["❯日本"],
    hiddenRows: 0,
    questionOutOfView: false,
    tooLow: false,
    blank: false,
    plain: true,
    underEcho: false,
    inList: false,
  });

  const now = await readTerminal("❯ 日本 [Image #1]");
  assert.strictEqual(now.text, "❯日本[Image#1]");
  assert.strictEqual(labelShown(before, now), true);

  const behind = await readTerminal("❯ 日本 [Image #1] and\x1b[4D");
  assert.strictEqual(behind.text, "❯日本[Image#1]");
});

/* A cut-off prompt box with the cursor at the end of its last row. */
function cutOffScreen(hidden: number, rows: string[], below = "────────"): Screen {
  return {
    cols: 40,
    cursor: [rows.at(-1)!.length, rows.length],
    rows: [`─── ↑ ${hidden} more ───`, ...rows, below],
    shaded: [],
  };
}

test("the rows of a cut-off draft are read without the rule above them", function () {
  const { text, rows, hiddenRows } = read(cutOffScreen(6, ["  eleven twelve", "  thirteen"]));
  assert.deepStrictEqual(
    { text, rows, hiddenRows },
    { text: "eleventwelvethirteen", rows: ["eleventwelve", "thirteen"], hiddenRows: 6 },
  );
});

test("the words of a cut-off draft's rule count only at a prompt box", function () {
  assert.strictEqual(read(cutOffScreen(6, ["  eleven"], "● done")).hiddenRows, 0);
});

test("a cut-off draft still holds its label when the box shows more or fewer rows", function () {
  const low = read(cutOffScreen(7, ["  fifteen", "  sixteen [Image #1]"]));
  const high = read(cutOffScreen(6, ["  fourteen", "  fifteen", "  sixteen [Image #1]"]));
  assert.strictEqual(labelHolds(low, high), true);
  assert.strictEqual(labelHolds(high, low), true);
  assert.strictEqual(labelHolds(low, read(promptScreen(""))), false);
});

test("a question out of view is seen by the overlay's background, behind wide characters too", async function () {
  const overlay = " Waiting for your answer ↓ ";
  const screen = (row: string) => "\x1b[?1049h\x1b[5;1H" + row + "\r";
  const lies = await readTerminal(screen("  日本 \x1b[48;5;237m" + overlay + "\x1b[0m"));
  assert.strictEqual(lies.questionOutOfView, true);
  const printed = await readTerminal(screen("  日本 " + overlay));
  assert.strictEqual(printed.questionOutOfView, false);
  const higher = await readTerminal(
    "\x1b[?1049h\x1b[4;1H\x1b[48;5;237m" + overlay + "\x1b[0m\r",
  );
  assert.strictEqual(higher.questionOutOfView, false);
});

test("a rule is the prompt box's only with the cursor in it, not behind it", async function () {
  const rule = "\x1b[?1049h\x1b[5;1H" + "─".repeat(40);
  assert.strictEqual((await readTerminal(rule)).tooLow, false);
  assert.strictEqual((await readTerminal(rule + "\r")).tooLow, false);
  assert.strictEqual((await readTerminal(rule + "\x1b[3G")).tooLow, true);
});

test("a prompt below the scrollback is read at the cursor's own row", async function () {
  const reading = await readTerminal("line\r\n".repeat(12) + "❯ [Image #2]");
  assert.strictEqual(reading.text, "❯[Image#2]");
});

test("a background of its own left of the cursor is seen in the emulator", async function () {
  const before = await readTerminal("❯ ");
  const echo = await readTerminal("\x1b[48;5;237m❯ [Image #4]");
  assert.strictEqual(echo.plain, false);
  assert.strictEqual(labelShown(before, echo), false);
});

const PNG = { type: "image/png" };
const JPEG = { type: "image/jpeg" };
const PDF = { type: "application/pdf" };

test("a paste with plain text is text, whatever else it holds", function () {
  assert.deepStrictEqual(handedOver({ text: "words", files: [PNG] }), {
    kind: "text",
    images: [],
  });
});

test("a paste with images and no plain text is those images", function () {
  assert.deepStrictEqual(handedOver({ text: "", files: [PNG, PDF, JPEG] }), {
    kind: "images",
    images: [PNG, JPEG],
  });
});

test("a paste with neither text nor an image is nothing", function () {
  assert.strictEqual(handedOver({ text: "", files: [PDF] }).kind, "nothing");
  assert.strictEqual(handedOver({ text: "", files: [] }).kind, "nothing");
});

test("in a drop the image files win over the text", function () {
  assert.deepStrictEqual(handedOver({ text: "https://a.example/p.png", files: [PNG] }, true), {
    kind: "images",
    images: [PNG],
  });
});

test("a drop without image files is nothing", function () {
  assert.strictEqual(handedOver({ text: "words", files: [PDF] }, true).kind, "nothing");
});

function from(source: ImageSource, state?: Partial<Omit<Composing, "from">>) {
  return destination({
    from: source,
    messageFocused: false,
    messageText: "",
    pending: 0,
    ...state,
  });
}

test("an image given to the terminal goes into the prompt", function () {
  const composing = { messageFocused: true, messageText: "look", pending: 2 };
  assert.strictEqual(from("terminal", composing), "prompt");
});

test("an image given to the message box is pending", function () {
  assert.strictEqual(from("message-box"), "pending");
});

test("the button's image is pending while a message is being composed", function () {
  assert.strictEqual(from("button", { messageFocused: true }), "pending");
  assert.strictEqual(from("button", { messageText: "look" }), "pending");
  assert.strictEqual(from("button", { pending: 1 }), "pending");
});

test("the button's image goes into the prompt when nothing is being composed", function () {
  assert.strictEqual(from("button"), "prompt");
});

function bytesOf(head: string, length?: number) {
  const bytes = new Uint8Array(length || head.length);
  bytes.set(Array.from(head, (character) => character.charCodeAt(0)));
  return bytes;
}

const LIMITS: ImageLimits = {
  maxBytes: 5242880,
  types: ["image/png", "image/jpeg", "image/gif", "image/webp"],
};
const HEADS = {
  "image/png": "\x89PNG\r\n\x1a\n",
  "image/jpeg": "\xff\xd8\xff\xe0",
  "image/gif": "GIF89a",
  "image/webp": "RIFF\x01\x02\x03\x04WEBP",
};

test("the type of an image is read from its first bytes", function () {
  for (const [type, head] of Object.entries(HEADS)) {
    assert.strictEqual(imageType(bytesOf(head)), type);
  }
  assert.strictEqual(imageType(bytesOf("GIF87a")), "image/gif");
});

test("bytes that only resemble an image have no type", function () {
  for (const head of ["", "\x89PNG", "RIFF\x01\x02\x03\x04WAVE", "GIF88a", "<svg/>"]) {
    assert.strictEqual(imageType(bytesOf(head)), null);
  }
});

test("an image of a taken type up to the limit is sent as it is", function () {
  for (const head of Object.values(HEADS)) {
    assert.strictEqual(sendForm(bytesOf(head), LIMITS), "asIs");
  }
  assert.strictEqual(sendForm(bytesOf(HEADS["image/png"], LIMITS.maxBytes), LIMITS), "asIs");
});

test("an image over the limit is made smaller", function () {
  const bytes = bytesOf(HEADS["image/png"], LIMITS.maxBytes + 1);
  assert.strictEqual(sendForm(bytes, LIMITS), "smaller");
});

test("an image of another type is made smaller", function () {
  assert.strictEqual(sendForm(bytesOf("BM"), LIMITS), "smaller");
  const onlyPng: ImageLimits = { maxBytes: LIMITS.maxBytes, types: ["image/png"] };
  assert.strictEqual(sendForm(bytesOf(HEADS["image/gif"]), onlyPng), "smaller");
});

test("an image of just the limit fits, one byte more does not", function () {
  const limits = { maxBytes: 5242880, types: [] };
  assert.strictEqual(fits(5242880, limits), true);
  assert.strictEqual(fits(5242881, limits), false);
});

test("the longest edge is drawn at most 2000 long", function () {
  assert.deepStrictEqual(drawnSize(4000, 3000), { width: 2000, height: 1500 });
  assert.deepStrictEqual(drawnSize(1000, 8000), { width: 250, height: 2000 });
});

test("an image is never drawn larger than it is", function () {
  assert.deepStrictEqual(drawnSize(640, 480), { width: 640, height: 480 });
});

test("an image is drawn at least 1 by 1", function () {
  assert.deepStrictEqual(drawnSize(100000, 1), { width: 2000, height: 1 });
  assert.deepStrictEqual(drawnSize(0, 0), { width: 1, height: 1 });
});

/* An intake whose images are made ready by hand: `finish(refusal)` ends the one under way. */
function newIntake() {
  const unasked: Done<string> = () => assert.fail("no image is being made ready");
  const prepared: string[] = [];
  const delivered: [string[], string[], boolean][] = [];
  const world = {
    prepared: prepared,
    delivered: delivered,
    done: unasked,
    intake: new ImageIntake<string>(function (image, done) {
      world.prepared.push(image);
      world.done = done;
    }),
    give: function (images: string[]) {
      world.intake.give(images, function (ready, refusals) {
        world.delivered.push([ready, refusals, world.intake.isBusy()]);
      });
    },
    finish: function (refusal?: string) {
      const image = world.prepared[world.prepared.length - 1];
      world.done(refusal || null, refusal ? undefined : image + "!");
    },
  };
  return world;
}

test("the images of a gesture are made ready one at a time and handed on together", function () {
  const world = newIntake();
  world.give(["a", "b"]);
  assert.deepStrictEqual(world.prepared, ["a"]);
  world.finish();
  assert.deepStrictEqual(world.prepared, ["a", "b"]);
  assert.deepStrictEqual(world.delivered, []);
  world.finish();
  assert.deepStrictEqual(world.delivered, [[["a!", "b!"], [], false]]);
});

test("a later gesture waits for an earlier one", function () {
  const world = newIntake();
  world.give(["a"]);
  world.give(["b"]);
  assert.deepStrictEqual(world.prepared, ["a"]);
  world.finish();
  assert.deepStrictEqual(world.delivered, [[["a!"], [], true]]);
  world.finish();
  assert.deepStrictEqual(world.delivered[1], [["b!"], [], false]);
});

test("a refused image leaves the others of its gesture in their order", function () {
  const world = newIntake();
  world.give(["a", "b", "c"]);
  world.finish();
  world.finish("no");
  world.finish();
  assert.deepStrictEqual(world.delivered, [[["a!", "c!"], ["no"], false]]);
});

test("what was given before a drop is never delivered, what is given after it is", function () {
  const world = newIntake();
  world.give(["a", "b"]);
  world.give(["c"]);
  const late = world.done;
  world.intake.drop();
  assert.strictEqual(world.intake.isBusy(), false);
  world.give(["d"]);
  late(null, "a!");
  assert.deepStrictEqual(world.prepared, ["a", "d"]);
  world.finish();
  assert.deepStrictEqual(world.delivered, [[["d!"], [], false]]);
});

function images(pending: PendingImages<string>) {
  return pending.list().map((entry) => entry.image);
}

function numbered(count: number) {
  return Array.from({ length: count }, (_, index) => "image " + (index + 1));
}

test("pending images are added in order, each waiting and with an id of its own", function () {
  const pending = new PendingImages<string>();
  assert.deepStrictEqual(pending.add(["a", "b"]), []);
  pending.add(["c"]);
  assert.deepStrictEqual(images(pending), ["a", "b", "c"]);
  assert.strictEqual(new Set(pending.list().map((entry) => entry.id)).size, 3);
  assert.ok(pending.list().every((entry) => entry.state === "waiting" && !entry.reason));
});

test("what does not fit among 10 pending images is given back", function () {
  const pending = new PendingImages<string>();
  pending.add(numbered(8));
  assert.deepStrictEqual(pending.add(["i", "j", "k", "l"]), ["k", "l"]);
  assert.strictEqual(pending.list().length, 10);
  assert.deepStrictEqual(pending.add(["m"]), ["m"]);
});

test("a pending image is removed by its id, once", function () {
  const pending = new PendingImages<string>();
  pending.add(["a", "b"]);
  const [first] = pending.list();
  assert.strictEqual(pending.remove(first.id)!.image, "a");
  assert.strictEqual(pending.remove(first.id), null);
  assert.deepStrictEqual(images(pending), ["b"]);
});

test("clearing gives back every pending image", function () {
  const pending = new PendingImages<string>();
  pending.add(["a", "b"]);
  assert.deepStrictEqual(
    pending.clear().map((entry) => entry.image),
    ["a", "b"],
  );
  assert.deepStrictEqual(pending.list(), []);
});

test("an image on its way is marked as being sent", function () {
  const pending = new PendingImages<string>();
  pending.add(["a"]);
  const [entry] = pending.list();
  pending.sending(entry.id);
  assert.strictEqual(pending.list()[0].state, "sending");
  pending.sending(entry.id + 1);
});

test("changing the list given out changes nothing pending", function () {
  const pending = new PendingImages<string>();
  pending.add(["a"]);
  pending.list()[0].state = "failed";
  assert.strictEqual(pending.list()[0].state, "waiting");
});

test("images not taken stay where they are, the first one failed with the reason", function () {
  const pending = new PendingImages<string>();
  pending.add(["a", "b"]);
  const sent = pending.list();
  sent.forEach((entry) => pending.sending(entry.id));
  pending.keep(sent, "no label");
  assert.deepStrictEqual(
    pending.list().map((entry) => [entry.image, entry.state, entry.reason]),
    [
      ["a", "failed", "no label"],
      ["b", "waiting", null],
    ],
  );
});

/* What the emulator hands over for the session after the program wrote `output`. */
function answers(output: string) {
  return new Promise<string[]>(function (resolve) {
    const term = new Terminal({ allowProposedApi: true, windowOptions: { getWinSizeChars: true } });
    const handed: string[] = [];
    term.onData((data) => handed.push(data));
    term.write(output, () => resolve(handed));
  });
}

test("the emulator's answers to queries are reports", async function () {
  const queries = {
    "device attributes": "\x1b[c",
    "secondary device attributes": "\x1b[>c",
    status: "\x1b[5n",
    "cursor position": "\x1b[6n",
    "cursor position in the first row": "\x1b[1;9H\x1b[6n",
    "private cursor position": "\x1b[?6n",
    "private mode": "\x1b[?2004$p",
    "ANSI mode": "\x1b[4$p",
    "size in characters": "\x1b[18t",
    "status string": "\x1bP$qm\x1b\\",
  };
  for (const [name, query] of Object.entries(queries)) {
    const handed = await answers(query);
    assert.strictEqual(handed.length, 1, name + " is not answered");
    assert.strictEqual(isReport(handed[0]), true, name);
  }
  for (const report of ["\x1b[I", "\x1b[O", "\x1b[?997;1n", "\x1b]11;rgb:0000/0000/0000\x1b\\"]) {
    assert.strictEqual(isReport(report), true, JSON.stringify(report));
  }
});

test("the emulator's mouse reports are its own, one or several at once", function () {
  for (const report of ["\x1b[<0;5;5M", "\x1b[<0;5;5m", "\x1b[<64;120;40M\x1b[<64;120;40M"]) {
    assert.strictEqual(isReport(report), true, JSON.stringify(report));
  }
});

test("keys and pastes are not the emulator's own reports", function () {
  const inputs = [
    "a",
    "\r",
    "\x1b",
    "\x1b[A",
    "\x1b[1;5C",
    "\x1bOR",
    "\x1b[1;2R",
    "\x1b[1;5R",
    "\x1b[Z",
    "\x1b[3~",
    "\x1b[97;5u",
    "\x1b]",
    "\x1bP",
    "\x1bc",
    "\x1b[200~/tmp/a.png\x1b[201~",
    "\x1b[<0;5;5Ma",
    "a\x1b[<0;5;5M",
    "\x1b[<0;5M",
  ];
  for (const input of inputs) {
    assert.strictEqual(isReport(input), false, JSON.stringify(input));
  }
});

test("images kept without a reason all wait", function () {
  const pending = new PendingImages<string>();
  pending.add(["a", "b"]);
  const sent = pending.list();
  pending.sending(sent[0].id);
  pending.keep(sent);
  assert.deepStrictEqual(
    pending.list().map((entry) => [entry.image, entry.state, entry.reason]),
    [
      ["a", "waiting", null],
      ["b", "waiting", null],
    ],
  );
});

test("images put back stand first, each in the state it was in", function () {
  const pending = new PendingImages<string>();
  pending.add(["a", "b"]);
  pending.keep(pending.list(), "no label");
  const left = pending.list();
  pending.clear();
  pending.add(["later"]);
  pending.putBack(left);
  assert.deepStrictEqual(
    pending.list().map((entry) => [entry.image, entry.state, entry.reason]),
    [
      ["a", "failed", "no label"],
      ["b", "waiting", null],
      ["later", "waiting", null],
    ],
  );
});

test("an image not taken is accepted as the eleventh", function () {
  const pending = new PendingImages<string>();
  const straight = pending.enter("straight");
  pending.add(numbered(10));
  pending.keep([straight], "no label");
  assert.strictEqual(pending.list().length, 11);
});

test("images not taken stand before those added later, in the order given", function () {
  const pending = new PendingImages<string>();
  pending.add(["earlier"]);
  const first = pending.enter("first");
  const second = pending.enter("second");
  pending.add(["later"]);
  pending.keep([first, second], "no label");
  assert.deepStrictEqual(images(pending), ["earlier", "first", "second", "later"]);
});

/* A Ctrl+V on a fake clock; `keys` records each key given back. */
function pasteKey() {
  const clock = newClock();
  const keys: string[] = [];
  const key = new PasteKey(() => keys.push("given back"), clock);
  return { clock: clock, keys: keys, key: key };
}

type TestClock = Clock & {
  pending: () => number;
  advance: (ms: number) => void;
  sleep: (ms: number) => void;
};

/* A clock the test moves by hand. `advance` runs each timer at its due time, `sleep` runs them all
   late, at the end, as in a page that was asleep. */
function newClock(): TestClock {
  let now = 0;
  let lastId = 0;
  const timers = new Map<Timer, { callback: () => void; due: number }>();
  function runNext(until: number) {
    const due = [...timers].filter(([, timer]) => timer.due <= until);
    if (!due.length) return false;
    const [id, timer] = due.reduce((a, b) => (b[1].due < a[1].due ? b : a));
    timers.delete(id);
    now = Math.max(now, timer.due);
    timer.callback();
    return true;
  }
  return {
    now: function () {
      return now;
    },
    setTimeout: function (callback, ms) {
      timers.set(++lastId, { callback: callback, due: now + ms });
      return lastId;
    },
    clearTimeout: function (id) {
      timers.delete(id);
    },
    pending: function () {
      return timers.size;
    },
    advance: function (ms) {
      const until = now + ms;
      while (runNext(until));
      now = until;
    },
    sleep: function (ms) {
      now += ms;
      while (runNext(now));
    },
  };
}

for (const kind of ["text", "images"] as const) {
  test("a paste with " + kind + " within the wait takes the key's place", function () {
    const { clock, keys, key } = pasteKey();
    key.press();
    clock.advance(249);
    assert.strictEqual(key.pasted(kind), kind);
    clock.advance(10000);
    assert.deepStrictEqual(keys, []);
    assert.strictEqual(clock.pending(), 0);
  });
}

test("a paste with nothing gives the key back once and is stopped", function () {
  const { clock, keys, key } = pasteKey();
  key.press();
  assert.strictEqual(key.pasted("nothing"), "ignore");
  clock.advance(10000);
  assert.deepStrictEqual(keys, ["given back"]);
  assert.strictEqual(key.pasted("text"), "text");
});

test("without a paste the key is given back after 250 ms, once", function () {
  const { clock, keys, key } = pasteKey();
  key.press();
  clock.advance(249);
  assert.deepStrictEqual(keys, []);
  clock.advance(1);
  assert.deepStrictEqual(keys, ["given back"]);
  clock.advance(10000);
  key.otherKey();
  assert.deepStrictEqual(keys, ["given back"]);
});

test("another key during the wait gives Ctrl+V back first", function () {
  const { clock, keys, key } = pasteKey();
  key.press();
  key.otherKey();
  keys.push("other key");
  clock.advance(10000);
  assert.deepStrictEqual(keys, ["given back", "other key"]);
});

test("another key with no wait gives nothing back", function () {
  const { keys, key } = pasteKey();
  key.otherKey();
  assert.deepStrictEqual(keys, []);
});

test("a second Ctrl+V gives the first back and waits for itself", function () {
  const { clock, keys, key } = pasteKey();
  key.press();
  clock.advance(200);
  key.press();
  assert.strictEqual(keys.length, 1);
  clock.advance(249);
  assert.strictEqual(keys.length, 1);
  clock.advance(1);
  assert.strictEqual(keys.length, 2);
});

test("the paste of a key already given back is ignored once", function () {
  const { clock, key } = pasteKey();
  key.press();
  clock.advance(250);
  clock.advance(999);
  assert.strictEqual(key.pasted("text"), "ignore");
  assert.strictEqual(key.pasted("text"), "text");
  assert.strictEqual(clock.pending(), 0);
});

test("the paste of a key given back for another key is ignored", function () {
  const { key } = pasteKey();
  key.press();
  key.otherKey();
  assert.strictEqual(key.pasted("images"), "ignore");
});

test("a paste a second after the key was given back is handled by its content", function () {
  const { clock, key } = pasteKey();
  key.press();
  clock.advance(250);
  clock.advance(1000);
  assert.strictEqual(key.pasted("images"), "images");
});

test("a paste without a press is handled by its content", function () {
  const { keys, key } = pasteKey();
  assert.strictEqual(key.pasted("text"), "text");
  assert.strictEqual(key.pasted("images"), "images");
  assert.strictEqual(key.pasted("nothing"), "leave");
  assert.deepStrictEqual(keys, []);
});

test("cancelling a wait gives nothing back", function () {
  const { clock, keys, key } = pasteKey();
  key.press();
  key.cancel();
  clock.advance(10000);
  assert.deepStrictEqual(keys, []);
  assert.strictEqual(key.pasted("nothing"), "leave");
});

function keyEvent(type: string, changes?: Partial<KeyboardEvent>): TerminalKey {
  return {
    type: type,
    keyCode: 86,
    ctrlKey: true,
    shiftKey: false,
    altKey: false,
    metaKey: false,
    ...changes,
  };
}

test("the emulator sees no part of a Ctrl+V, also when Ctrl is released first", function () {
  const { key } = pasteKey();
  assert.strictEqual(key.withholds(keyEvent("keydown")), true);
  assert.strictEqual(key.withholds(keyEvent("keypress", { keyCode: 118 })), true);
  assert.strictEqual(key.withholds(keyEvent("keyup", { keyCode: 17, ctrlKey: false })), false);
  assert.strictEqual(key.withholds(keyEvent("keyup", { ctrlKey: false })), true);
  assert.strictEqual(key.withholds(keyEvent("keyup", { ctrlKey: false })), false);
});

for (const modifier of ["shiftKey", "altKey", "metaKey"]) {
  test("Ctrl+V with " + modifier + " is the emulator's", function () {
    const { clock, keys, key } = pasteKey();
    assert.strictEqual(key.withholds(keyEvent("keydown", { [modifier]: true })), false);
    assert.strictEqual(key.withholds(keyEvent("keyup", { [modifier]: true })), false);
    clock.advance(1000);
    assert.deepStrictEqual(keys, []);
  });
}

test("a V typed after a Ctrl+V whose release was lost is the emulator's as a whole", function () {
  const { key } = pasteKey();
  key.withholds(keyEvent("keydown"));
  assert.strictEqual(key.withholds(keyEvent("keydown", { ctrlKey: false })), false);
  assert.strictEqual(key.withholds(keyEvent("keypress", { ctrlKey: false })), false);
  assert.strictEqual(key.withholds(keyEvent("keyup", { ctrlKey: false })), false);
});

test("a key pressed during the wait passes behind the Ctrl+V given back", function () {
  const { keys, key } = pasteKey();
  key.withholds(keyEvent("keydown"));
  assert.strictEqual(key.withholds(keyEvent("keydown", { keyCode: 65, ctrlKey: false })), false);
  assert.deepStrictEqual(keys, ["given back"]);
});

test("each repeat of a held Ctrl+V is a press of its own", function () {
  const { clock, keys, key } = pasteKey();
  key.withholds(keyEvent("keydown"));
  key.withholds(keyEvent("keydown", { repeat: true }));
  assert.strictEqual(keys.length, 1);
  clock.advance(250);
  assert.strictEqual(keys.length, 2);
});

for (const way of ["a timeout", "an empty paste"]) {
  test("the key given back after " + way + " passes", function () {
    const clock = newClock();
    const passed: boolean[] = [];
    const key: PasteKey = new PasteKey(function () {
      passed.push(!key.withholds(keyEvent("keydown")));
    }, clock);
    key.withholds(keyEvent("keydown"));
    if (way === "a timeout") clock.advance(250);
    else key.pasted("nothing");
    clock.advance(5000);
    assert.deepStrictEqual(passed, [true]);
    assert.strictEqual(key.withholds(keyEvent("keydown")), true);
  });
}

test("a key handled while it is given back gives nothing more back", function () {
  const clock = newClock();
  let given = 0;
  const key: PasteKey = new PasteKey(function () {
    given += 1;
    key.otherKey();
  }, clock);
  key.press();
  key.otherKey();
  assert.strictEqual(given, 1);
});

test("the sentences are the ones shown", function () {
  assert.deepStrictEqual(SENTENCES, {
    uploading: "Uploading image…",
    waiting: "Waiting for the session…",
    looking: "Looking for the session's prompt…",
    noPrompt:
      "The board found no prompt at the terminal's cursor that can take an image. Close what is open there, or type something if the prompt's last line is empty, then send again. Nothing was sent; your message and images are kept.",
    unsteady:
      "The session's screen kept changing for 10 seconds, so the board could not find its prompt. Send again when it is calm. Nothing was sent; your message and images are kept.",
    notConnected:
      "The terminal is not connected to the session. Send again when it shows the session. Nothing was sent; your message and images are kept.",
    noLabelInSend:
      "Image not confirmed: look for [Image #N] in the terminal. The board did not see it within 10 seconds, but it may be in the session's prompt. Your message was not sent; it and your images are kept. If the label shows within a minute and nothing is typed or changed, they go out by themselves.",
    noLabel:
      "Image not confirmed: look for [Image #N] in the terminal. The board did not see it within 10 seconds, but it may be in the session's prompt. The image is kept at the message box.",
    uploadTooSlow:
      "The image could not be uploaded within 90 seconds. The connection may be too slow. Nothing was sent; your message and images are kept.",
    couldNotCheckInSend:
      "Image not confirmed: look for [Image #N] in the terminal. The board could not check whether the session took it. Your message was not sent; it and your images are kept. If the label shows within a minute and nothing more is typed or changed, they go out by themselves.",
    couldNotCheck:
      "Image not confirmed: look for [Image #N] in the terminal. The board could not check whether the session took it. It is kept at the message box; if the label is there, remove the image here.",
    questionBeforePaste:
      "The session is waiting for your answer, out of view. Scroll down in the terminal and answer it, then send again. Nothing was sent; your message and images are kept.",
    questionAfterPasteInSend:
      "Image not confirmed: look for [Image #N] in the terminal. The session is waiting for your answer, out of view. Your message was not sent; it and your images are kept. If the label shows within a minute and nothing more is typed or changed, they go out by themselves.",
    questionAfterPaste:
      "Image not confirmed: look for [Image #N] in the terminal. The session is waiting for your answer, out of view. It is kept at the message box; if the label is there, remove the image here.",
    tooLowBeforePaste:
      "The terminal is too low to show the session's prompt. Close the keyboard or make the terminal taller, then send again. Nothing was sent; your message and images are kept.",
    tooLowAfterPasteInSend:
      "Image not confirmed: look for [Image #N] in the terminal. The terminal is too low to show the session's prompt. Your message was not sent; it and your images are kept. If the label shows within a minute and nothing more is typed or changed, they go out by themselves.",
    tooLowAfterPaste:
      "Image not confirmed: look for [Image #N] in the terminal. The terminal is too low to show the session's prompt. It is kept at the message box; if the label is there, remove the image here.",
    stillNotConfirmed:
      "Image still not confirmed: look for [Image #N] in the terminal. The board stopped watching for it, so nothing goes out by itself any more. Your message was not sent; it and your images are kept.",
    messageKept: "Your message was not sent; it is kept.",
    mayBeInPrompt:
      "This image may already be in the session's prompt: look at the terminal for [Image #N]. Nothing was sent. Send again to attach it once more, or send the text alone.",
    mayBeInPromptNoText:
      "This image may already be in the session's prompt: look at the terminal for [Image #N]. Nothing was sent. Send again to attach it once more, or remove it here.",
    promptChanged:
      "The image's label showed, then the prompt changed. Nothing more was sent; look at the terminal.",
    inAgentList:
      "The images are in the prompt, but the cursor is in the list of agents below it, where Enter would not send them. Press Escape in the terminal, then Enter.",
    lateLabel: "The session took the image after all. It is in the prompt.",
    noPaste: "the session's program takes no paste at the moment",
    notRegistered: "a session that has not registered yet takes no images",
    tooMany: "at most 10 images can wait at the message box",
    unreadable: "this browser cannot read the image",
    tooLarge: "the image is larger than 5 MiB, even when made smaller",
  });
  assert.strictEqual(uploadingSentence(2, 3), "Uploading image 2 of 3…");
});

test("a Send stopped after some images says how many are in the prompt", function () {
  assert.strictEqual(
    stoppedSendSentence(2, SENTENCES.noLabel),
    "The message was not sent. 2 images are already in the session's prompt; the others are kept here. The next one is not confirmed: look for its [Image #N] in the terminal. The board did not see it within 10 seconds. If its label shows within a minute and nothing is typed or changed, the rest goes out by itself.",
  );
  assert.strictEqual(
    stoppedSendSentence(1, SENTENCES.couldNotCheck),
    "The message was not sent. 1 image is already in the session's prompt; the others are kept here. The next one is not confirmed: look for its [Image #N] in the terminal. The board could not check whether the session took it. If its label shows within a minute and nothing more is typed or changed, the rest goes out by itself.",
  );
  assert.strictEqual(
    stoppedSendSentence(1, SENTENCES.stillNotConfirmed),
    "The message was not sent. 1 image is already in the session's prompt; the others are kept here. The next one is still not confirmed: look for its [Image #N] in the terminal. The board stopped watching for it, so nothing goes out by itself any more.",
  );
  assert.strictEqual(
    stoppedSendSentence(1, SENTENCES.questionAfterPaste),
    "The message was not sent. 1 image is already in the session's prompt; the others are kept here. The next one is not confirmed: look for its [Image #N] in the terminal. The session is waiting for your answer, out of view. If its label shows within a minute and nothing more is typed or changed, the rest goes out by itself.",
  );
  assert.strictEqual(
    stoppedSendSentence(1, SENTENCES.questionBeforePaste),
    "The message was not sent. 1 image is already in the session's prompt; the others are kept here. The session is waiting for your answer, out of view. Scroll down in the terminal and answer it, then send again.",
  );
  assert.strictEqual(
    stoppedSendSentence(1, SENTENCES.tooLowAfterPaste),
    "The message was not sent. 1 image is already in the session's prompt; the others are kept here. The next one is not confirmed: look for its [Image #N] in the terminal. The terminal is too low to show the session's prompt. If its label shows within a minute and nothing more is typed or changed, the rest goes out by itself.",
  );
  assert.strictEqual(
    stoppedSendSentence(1, SENTENCES.tooLowBeforePaste),
    "The message was not sent. 1 image is already in the session's prompt; the others are kept here. The terminal is too low to show the session's prompt. Close the keyboard or make the terminal taller, then send again.",
  );
  assert.strictEqual(
    stoppedSendSentence(1, SENTENCES.noPrompt),
    "The message was not sent. 1 image is already in the session's prompt; the others are kept here. The board found no prompt at the terminal's cursor for the next one.",
  );
  assert.strictEqual(
    stoppedSendSentence(1, SENTENCES.unsteady),
    "The message was not sent. 1 image is already in the session's prompt; the others are kept here. The session's screen kept changing for 10 seconds, so the board could not find its prompt for the next one.",
  );
  assert.strictEqual(
    stoppedSendSentence(1, SENTENCES.notConnected),
    "The message was not sent. 1 image is already in the session's prompt; the others are kept here. The terminal is not connected to the session.",
  );
  assert.strictEqual(
    stoppedSendSentence(2, SENTENCES.uploadTooSlow),
    "The message was not sent. 2 images are already in the session's prompt; the others are kept here. The next one could not be uploaded within 90 seconds.",
  );
  assert.strictEqual(
    stoppedSendSentence(1, "the session does not answer"),
    "The message was not sent. 1 image is already in the session's prompt; the others are kept here. the session does not answer",
  );
});

/* What a Send says that stops before its message with all its images in the prompt. */
const ALL_IN_PROMPT = {
  questionWithText:
    "Your message was not sent; it is kept. 1 image is already in the session's prompt. The session is waiting for your answer, out of view. Scroll down in the terminal and answer it, then send again.",
  questionWithoutText:
    "1 image is already in the session's prompt, but was not sent. The session is waiting for your answer, out of view. Scroll down in the terminal and answer it, then press Enter in the terminal.",
  twoAndQuestionWithoutText:
    "2 images are already in the session's prompt, but were not sent. The session is waiting for your answer, out of view. Scroll down in the terminal and answer it, then press Enter in the terminal.",
  tooLowWithText:
    "Your message was not sent; it is kept. 1 image is already in the session's prompt. The terminal is too low to show the session's prompt. Close the keyboard or make the terminal taller, then send again.",
  twoAndTooLowWithText:
    "Your message was not sent; it is kept. 2 images are already in the session's prompt. The terminal is too low to show the session's prompt. Close the keyboard or make the terminal taller, then send again.",
  tooLowWithoutText:
    "1 image is already in the session's prompt, but was not sent. The terminal is too low to show the session's prompt. Close the keyboard or make the terminal taller, then press Enter in the terminal.",
};

test("no sentence names what the session might be showing", function () {
  const reasons = Object.values(SENTENCES);
  for (const sentence of [
    ...reasons,
    ...reasons.map((reason) => stoppedSendSentence(1, reason)),
    ...Object.values(ALL_IN_PROMPT),
  ]) {
    assert.doesNotMatch(sentence, /question|menu|transcript/i);
  }
});

/* A prompt that holds `text` in a terminal wide enough for it. */
function promptScreen(text: string): Screen {
  return { cols: 200, cursor: [2 + text.length, 1], rows: ["────────", "❯ " + text], shaded: [] };
}

function labelCase(name: string) {
  return screens.label.find((screen) => screen.name === name)!;
}

/* For a case in which the screen must not be read: a reading of it throws. */
const NO_SCREEN = null as unknown as Screen;
/* What the page answers while the screen cannot be read. */
const UNREADABLE: Readiness[] = ["wait", "disconnected"];
const NO_PROMPT = labelCase("a picker covers the prompt").before;
const QUESTION_OUT_OF_VIEW = screens.prompts.find(
  (screen) => screen.name === "a question out of view below a scrolled-up view, 36 by 14",
)!.screen;
const TOO_LOW = screens.prompts.find(
  (screen) =>
    screen.name ===
    "a terminal of 5 rows shows only the rule of the prompt box, empty while Claude is idle",
)!.screen;
const [A, B, C, D] = ["a", "b", "c", "d"].map((image, index) => ({ id: index + 1, image: image }));

type LineImage = { id: number; image: string };
type Write = {
  kind: "paste" | "message" | "taken";
  image?: string;
  at: number;
  held: boolean;
  inSend: string[];
};
type World = {
  clock: TestClock;
  line: ImageLine<LineImage>;
  calls: string[];
  log: string[];
  held: boolean;
  readiness: Readiness;
  screen: Screen;
  prompt: string;
  labels: number;
  labelAfter: number | null;
  reads: number;
  refusals: Record<string, string>;
  uploads: (() => void)[] | null;
  cancelled: string[];
  roomAsked: number;
  writes: Write[];
  atMessageBox: Set<number>;
  inSend: string[];
  messageText: string;
  statuses: [string | null, boolean][];
  show: (screen: Screen) => void;
  type: (more: string, text?: string) => void;
  showLabel: () => void;
  send: (sent: LineImage[], text: string) => void;
  ready: (readiness: Readiness) => void;
  take: () => string[];
};

/* An image line on a fake page, clock and session. The session shows a label 40 ms after a paste,
   or after `labelAfter` ms, or never when that is null. `calls` holds all that the line did, except
   that `reads` only counts the readings and that `hold` and `release` are only in `log`, which holds
   them among the calls. */
function newWorld(): World {
  const clock = newClock();

  function record(call: string) {
    world.calls.push(call);
    world.log.push(call);
  }
  function write(kind: Write["kind"], image?: string) {
    world.writes.push({
      kind: kind,
      image: image,
      at: clock.now(),
      held: world.held,
      inSend: world.inSend,
    });
  }

  const page: LinePage<LineImage> = {
    readiness: () => world.readiness,
    read: function () {
      assert.ok(!UNREADABLE.includes(world.readiness), "read while the screen cannot be read");
      world.reads += 1;
      return read(world.screen);
    },
    hold: function () {
      world.held = true;
      world.log.push("hold");
    },
    release: function () {
      assert.ok(world.held, "a release without a hold");
      world.held = false;
      world.log.push("release");
    },
    upload: function (image, done) {
      record("upload " + image.image);
      const answer = function () {
        const refusal = world.refusals[image.image];
        if (refusal) done(refusal);
        else done(null, image.image);
      };
      if (world.uploads) world.uploads.push(answer);
      else answer();
      return function () {
        world.cancelled.push(image.image);
        done("cancelled");
      };
    },
    makeRoom: () => void (world.roomAsked += 1),
    paste: function (path) {
      record("paste " + path);
      write("paste", path);
      if (world.labelAfter !== null) clock.setTimeout(world.showLabel, world.labelAfter);
    },
    sendMessage: function (text) {
      record("message " + text);
      write("message");
      world.type("", "");
    },
    pressEnter: function () {
      record("enter");
      write("message");
      world.type("", "");
    },
    taken: function (image) {
      record("taken " + image.image);
      write("taken", image.image);
      return world.atMessageBox.delete(image.id);
    },
    kept: function (images, reason) {
      record("kept " + images.map((image) => image.image).join(" ") + ": " + reason);
      images.forEach((image) => world.atMessageBox.add(image.id));
    },
    resume: function (images, text) {
      const same =
        images.length === world.atMessageBox.size &&
        images.every((image) => world.atMessageBox.has(image.id));
      return same && text === world.messageText;
    },
    status: function (sentence, underWay) {
      record("status: " + sentence);
      world.statuses.push([sentence, !!underWay]);
    },
    replaceStatus: function (said, sentence) {
      if (world.statuses.at(-1)?.[0] === said) page.status(sentence);
    },
    ended: (sent) => record(sent ? "sent" : "not sent"),
    idle: () => record("idle"),
  };
  const line = new ImageLine(page, clock);
  const world: World = {
    clock: clock,
    line: line,
    calls: [],
    log: [],
    held: false,
    readiness: "ready",
    screen: promptScreen(""),
    prompt: "",
    labels: 0,
    labelAfter: 40,
    reads: 0,
    refusals: {},
    /* The callbacks of uploads left unanswered, when it is a list. */
    uploads: null,
    /* The images whose upload was cancelled. A cancelled upload still answers. */
    cancelled: [],
    roomAsked: 0,
    writes: [],
    atMessageBox: new Set(),
    inSend: [],
    /* What the message box holds beside the images of `atMessageBox`. */
    messageText: "",
    /* Every sentence with whether it is about work that goes on. */
    statuses: [],
    show: function (screen) {
      world.screen = screen;
      line.changed();
    },
    /* The prompt now holds `text`, or what it held and `more`. */
    type: function (more, text) {
      world.prompt = (text === undefined ? world.prompt : text) + more;
      world.show(promptScreen(world.prompt));
    },
    showLabel: function () {
      world.labels += 1;
      world.type("[Image #" + world.labels + "]");
    },
    /* Images from the message box, as new values each time, like the list of pending images. */
    send: function (sent, text) {
      sent.forEach((image) => world.atMessageBox.add(image.id));
      world.inSend = sent.map((image) => image.image);
      world.messageText = text;
      line.send(
        sent.map((image) => ({ ...image })),
        text,
      );
    },
    ready: function (readiness) {
      world.readiness = readiness;
      line.changed();
    },
    take: function () {
      return world.calls.splice(0);
    },
  };
  return world;
}

/* What holds in every case: a message or Enter only with all labels of its Send there and at least
   500 ms after the last one, and no paste while another image waits for its label. A paste is
   written while the prompt is held, and no idle line holds it. */
function checkWrites(world: World) {
  if (!world.line.phase) assert.strictEqual(world.held, false, "an idle line holds the prompt");
  let waiting: Write | null = null;
  let lastLabel = -Infinity;
  const taken = new Set<string | undefined>();
  for (const write of world.writes) {
    if (write.kind === "taken") {
      taken.add(write.image);
      lastLabel = write.at;
      waiting = null;
    } else if (write.kind === "paste") {
      assert.ok(!waiting || write.at >= waiting.at + 10000, "a paste while an image waits");
      assert.ok(write.held, "a paste without a hold");
      waiting = write;
    } else {
      assert.ok(write.at >= lastLabel + 500, "a message too soon after a label");
      assert.ok(!waiting || write.at >= waiting.at + 10000, "a message while an image waits");
      assert.ok(
        write.inSend.every((image) => taken.has(image)),
        "a message without its images",
      );
    }
  }
}

function lineTest(
  name: string,
  run: (world: World, line: World["line"], clock: TestClock) => void,
) {
  test("line: " + name, function () {
    const world = newWorld();
    run(world, world.line, world.clock);
    checkWrites(world);
  });
}

const status = (sentence: string | null) => "status: " + sentence;
/* The log without the renewals of a hold. */
const turns = (world: World) =>
  world.log.filter((call, at, log) => call !== "hold" || log[at - 1] !== "hold");
const count = (world: World, call: string) => world.log.filter((one) => one === call).length;
const UPLOADING = status(SENTENCES.uploading);
const WAITING = status(SENTENCES.waiting);
const LOOKING = status(SENTENCES.looking);
const FIRST_OF_ONE = uploadingSentence(1, 1);
const DONE = [status(null), "idle"];
/* From the start of a paste to its path in the prompt: two pairs of readings. */
const TO_PASTE = 200;

function stopped(images: string, reason: string, sentence?: string) {
  return ["kept " + images + ": " + reason, status(sentence || reason)];
}

lineTest("a label at once", function (world, line, clock) {
  line.pasteImages([A]);
  clock.advance(TO_PASTE + 40);
  assert.deepStrictEqual(world.take(), [UPLOADING, "upload a", WAITING, "paste a", "taken a"]);
  clock.advance(499);
  assert.deepStrictEqual(world.take(), []);
  assert.strictEqual(line.isBusy(), true);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), DONE);
  assert.strictEqual(line.isBusy(), false);
  assert.strictEqual(clock.pending(), 0);
});

lineTest("a timer that wakes a fraction of a millisecond early holds nothing up", function (world, line, clock) {
  const onTime = clock.setTimeout;
  clock.setTimeout = (callback, ms) => onTime(callback, ms < 1 ? ms : ms - 0.4);
  world.send([A], "");
  clock.advance(5000);
  assert.deepStrictEqual(world.take().slice(-4), ["enter", "sent", ...DONE]);
});

lineTest("only a sentence about work that goes on is told as such", function (world, line, clock) {
  world.labelAfter = null;
  line.pasteImages([A]);
  clock.advance(60000);
  assert.deepStrictEqual(world.statuses, [
    [SENTENCES.uploading, true],
    [SENTENCES.waiting, true],
    [SENTENCES.noLabel, false],
  ]);
});

lineTest("output with nothing in the line does not ask the page anything", function (world, line) {
  world.screen = NO_SCREEN;
  Object.defineProperty(world, "readiness", {
    get: () => assert.fail("asked for the readiness"),
  });
  line.changed();
  assert.deepStrictEqual(world.take(), []);
});

lineTest("a label late but in time", function (world, line, clock) {
  world.labelAfter = 9999;
  world.send([A], "look");
  clock.advance(TO_PASTE + 9999 + 500);
  assert.deepStrictEqual(world.take(), [
    status("Uploading image 1 of 1…"),
    "upload a",
    WAITING,
    "paste a",
    "taken a",
    "message look",
    "sent",
    ...DONE,
  ]);
});

lineTest("no label for a pasted image", function (world, line, clock) {
  world.labelAfter = null;
  line.pasteImages([A]);
  clock.advance(TO_PASTE + 9999);
  assert.deepStrictEqual(world.take(), [UPLOADING, "upload a", WAITING, "paste a"]);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), [...stopped("a", SENTENCES.noLabel), "idle"]);
  assert.strictEqual(line.isBusy(), false);
});

lineTest("no label in a Send", function (world, line, clock) {
  world.labelAfter = null;
  world.send([A, B], "look");
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    status("Uploading image 1 of 2…"),
    "upload a",
    WAITING,
    "paste a",
    ...stopped("a b", SENTENCES.noLabel, SENTENCES.noLabelInSend),
    "not sent",
    "idle",
  ]);
  assert.strictEqual(line.isSending(), false);
});

function missOne(world: World) {
  world.labelAfter = null;
  world.line.pasteImages([A]);
  world.clock.advance(TO_PASTE + 10000);
  world.take();
}

lineTest("a label after the wait has ended, nothing written since", function (world, line, clock) {
  missOne(world);
  clock.advance(5000);
  world.showLabel();
  assert.deepStrictEqual(world.take(), ["taken a", status(SENTENCES.lateLabel)]);
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), ["idle"]);
});

lineTest("a label after the wait has ended, something written since", function (world, line, clock) {
  missOne(world);
  line.wrote();
  world.showLabel();
  assert.deepStrictEqual(world.take(), ["taken a", status(SENTENCES.lateLabel)]);
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), ["idle"]);
});

lineTest("a label after the wait has ended and a text was sent", function (world, line, clock) {
  missOne(world);
  world.atMessageBox.clear();
  world.send([], "look");
  world.showLabel();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), ["message look", "sent", "idle"]);
});

lineTest("a label after the wait has ended, something written during it", function (world, line, clock) {
  world.labelAfter = null;
  line.pasteImages([A]);
  clock.advance(TO_PASTE + 5000);
  line.wrote();
  clock.advance(5000);
  assert.deepStrictEqual(world.take().slice(4), [...stopped("a", SENTENCES.couldNotCheck), "idle"]);
  world.showLabel();
  assert.deepStrictEqual(world.take(), ["taken a", status(SENTENCES.lateLabel)]);
});

lineTest("a label after the wait has ended, the image removed since", function (world, line, clock) {
  missOne(world);
  world.atMessageBox.delete(A.id);
  world.showLabel();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), ["taken a", "idle"]);
});

lineTest("a text right after a late label waits its 500 ms", function (world, line, clock) {
  missOne(world);
  world.showLabel();
  world.take();
  world.send([], "look");
  clock.advance(499);
  assert.deepStrictEqual(world.take(), []);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), ["message look", "sent", "idle"]);
});

lineTest("the late label of an image that is being sent again", function (world, line, clock) {
  missOne(world);
  world.uploads = [];
  world.send([A, B], "look");
  clock.advance(100);
  world.showLabel();
  assert.deepStrictEqual(world.take(), [
    status("Uploading image 1 of 2…"),
    "upload a",
    "taken a",
    status(SENTENCES.lateLabel),
  ]);
  assert.deepStrictEqual(world.cancelled, ["a"]);
  world.uploads!.shift()!();
  world.uploads = null;
  world.labelAfter = 40;
  clock.advance(500 + TO_PASTE + 40 + 500);
  assert.deepStrictEqual(world.take(), [
    status("Uploading image 2 of 2…"),
    "upload b",
    WAITING,
    "paste b",
    "taken b",
    "message look",
    "sent",
    ...DONE,
  ]);
});

for (const name of [
  "a label broken at its own space, behind three labels",
  "a label that ends at the last usable column",
  "a label in an empty prompt, older labels printed above",
  "a prompt of several lines",
  "a draft of three rows is cut off by the paste, 36 columns",
  "a cut-off draft loses one more row by the paste, the view scrolled up",
]) {
  lineTest(name, function (world, line, clock) {
    const { before, after } = labelCase(name);
    world.labelAfter = null;
    world.screen = before;
    line.pasteImages([A]);
    clock.advance(TO_PASTE);
    world.show(after);
    clock.advance(500);
    assert.deepStrictEqual(world.take(), [UPLOADING, "upload a", WAITING, "paste a", "taken a", ...DONE]);
  });
}

lineTest("labels and text before the new label", function (world, line, clock) {
  world.type("[Image #3] compare with ");
  world.send([A], "please");
  clock.advance(5000);
  assert.deepStrictEqual(world.take().slice(3), [
    "paste a",
    "taken a",
    "message please",
    "sent",
    ...DONE,
  ]);
});

for (const name of [
  "nothing changed",
  "a label printed above the prompt",
  "the cursor passes the echo of a sent prompt in mid-redraw",
  "the cursor passes the line under the echo in mid-redraw",
  "the path stays in the prompt as text",
  "an older label at the cursor of a cut-off draft, nothing new",
]) {
  lineTest("no new label: " + name, function (world, line, clock) {
    const { before, after } = labelCase(name);
    world.labelAfter = null;
    world.screen = before;
    world.send([A], "look");
    clock.advance(TO_PASTE);
    world.show(after);
    clock.advance(10000);
    assert.deepStrictEqual(world.take().slice(3), [
      "paste a",
      ...stopped("a", SENTENCES.noLabel, SENTENCES.noLabelInSend),
      "not sent",
      "idle",
    ]);
  });
}

for (const name of [
  "an old label comes back into sight when a picker closes",
  "a permission question is open, the label shows in a prompt below it",
  "an empty last line of a prompt of several lines",
]) {
  for (const look of ["upload", "paste"]) {
    lineTest(name + ", before the " + look, function (world, line, clock) {
      beginLook(world, look, () => (world.screen = labelCase(name).before));
      clock.advance(3000);
      assert.deepStrictEqual(world.take(), [LOOKING]);
      world.show(promptScreen(""));
      clock.advance(60000);
      assert.deepStrictEqual(world.take(), [beforeLook(look), ...afterLook(look)]);
    });
  }
}

/* Sends image A with "look" and brings the line to the start of its look before the "upload" or the
   "paste"; `prepare` sets what the session shows from then on. */
function beginLook(world: World, look: string, prepare: () => void) {
  if (look === "upload") {
    prepare();
    world.send([A], "look");
  } else {
    world.uploads = [];
    world.send([A], "look");
    world.clock.advance(100);
    prepare();
    world.uploads!.shift()!();
    world.uploads = null;
  }
  world.take();
}

/* What the line says in such a look, before it says that it is looking and after. */
function beforeLook(look: string) {
  return look === "upload" ? status(FIRST_OF_ONE) : WAITING;
}

/* All that the line does once such a look has found the prompt. */
function afterLook(look: string) {
  const rest = ["paste a", "taken a", "message look", "sent", ...DONE];
  return look === "upload" ? ["upload a", WAITING, ...rest] : rest;
}

type FailedLook = {
  prepare: (world: World) => void;
  goOn: (world: World, ms: number) => void;
  reason: string;
};

/* What the session may show through a whole look, with the sentence at its end. `goOn` passes the
   time. */
const goOnQuietly = (world: World, ms: number) => world.clock.advance(ms);
const FAILED_LOOKS: Record<string, FailedLook> = {
  "a screen without a prompt": {
    prepare: (world) => (world.screen = NO_PROMPT),
    goOn: goOnQuietly,
    reason: SENTENCES.noPrompt,
  },
  "a question out of view": {
    prepare: (world) => (world.screen = QUESTION_OUT_OF_VIEW),
    goOn: goOnQuietly,
    reason: SENTENCES.questionBeforePaste,
  },
  "a terminal too low for the prompt": {
    prepare: (world) => (world.screen = TOO_LOW),
    goOn: goOnQuietly,
    reason: SENTENCES.tooLowBeforePaste,
  },
  "readings that never agree": {
    prepare: () => {},
    goOn: function (world, ms) {
      for (let passed = 0; passed < ms; passed += 100) {
        world.type("x");
        world.clock.advance(Math.min(100, ms - passed));
      }
    },
    reason: SENTENCES.unsteady,
  },
  "a screen that is never parsed": {
    prepare: (world) => (world.readiness = "wait"),
    goOn: goOnQuietly,
    reason: SENTENCES.unsteady,
  },
  "a terminal that is not connected": {
    prepare: (world) => (world.readiness = "disconnected"),
    goOn: goOnQuietly,
    reason: SENTENCES.notConnected,
  },
};

for (const [name, { prepare, goOn, reason }] of Object.entries(FAILED_LOOKS)) {
  for (const look of ["upload", "paste"]) {
    lineTest(name + " to the end, before the " + look, function (world, line, clock) {
      beginLook(world, look, () => prepare(world));
      goOn(world, 999);
      assert.deepStrictEqual(world.take(), []);
      goOn(world, 1);
      assert.deepStrictEqual(world.take(), [LOOKING]);
      assert.deepStrictEqual(world.statuses.at(-1), [SENTENCES.looking, true]);
      goOn(world, 8999);
      assert.deepStrictEqual(world.take(), []);
      goOn(world, 1);
      assert.deepStrictEqual(world.take(), [...stopped("a", reason), "not sent", "idle"]);
      assert.deepStrictEqual(world.statuses.at(-1), [reason, false]);
      assert.strictEqual(clock.pending(), 0);
    });

    lineTest(name + " at first, then a prompt, before the " + look, function (world, line, clock) {
      beginLook(world, look, () => prepare(world));
      goOn(world, 3000);
      assert.deepStrictEqual(world.take(), [LOOKING]);
      world.readiness = "ready";
      world.type("", "");
      clock.advance(60000);
      assert.deepStrictEqual(world.take(), [beforeLook(look), ...afterLook(look)]);
    });
  }

  lineTest(name + ", and a second Send after the stop", function (world, line, clock) {
    beginLook(world, "upload", () => prepare(world));
    goOn(world, 10000);
    world.take();
    world.readiness = "ready";
    world.type("", "");
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), []);
    world.send([A], "look");
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), [status(FIRST_OF_ONE), ...afterLook("upload")]);
  });

  lineTest(name + " after a part was taken", function (world, line, clock) {
    world.send([A, B], "look");
    clock.advance(TO_PASTE + 40 + 500);
    world.take();
    prepare(world);
    line.changed();
    goOn(world, 10000);
    assert.deepStrictEqual(world.take(), [
      LOOKING,
      ...stopped("b", reason, stoppedSendSentence(1, reason)),
      "not sent",
      "idle",
    ]);
  });
}

for (const [first, last] of [
  ["a terminal that is not connected", "a screen without a prompt"],
  ["a screen without a prompt", "a terminal that is not connected"],
  ["a screen without a prompt", "a screen that is never parsed"],
]) {
  lineTest(first + ", at the limit " + last, function (world, line, clock) {
    beginLook(world, "upload", () => FAILED_LOOKS[first].prepare(world));
    clock.advance(9000);
    world.take();
    world.readiness = "ready";
    FAILED_LOOKS[last].prepare(world);
    line.changed();
    clock.advance(1000);
    assert.deepStrictEqual(world.take(), [
      ...stopped("a", FAILED_LOOKS[last].reason),
      "not sent",
      "idle",
    ]);
  });
}

lineTest("a look goes on with the second reading that agrees", function (world, line, clock) {
  world.screen = NO_PROMPT;
  line.pasteImages([A]);
  clock.advance(3000);
  world.take();
  world.type("", "");
  clock.advance(199);
  assert.deepStrictEqual(world.take(), []);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), [UPLOADING, "upload a", WAITING]);
});

lineTest("a look that ends within a second does not say so", function (world, line, clock) {
  world.screen = NO_PROMPT;
  line.pasteImages([A]);
  clock.advance(850);
  world.type("", "");
  clock.advance(150);
  assert.deepStrictEqual(world.take(), [UPLOADING, "upload a", WAITING]);
});

lineTest("a look whose timer fires ten minutes late finds the prompt", function (world, line, clock) {
  world.send([A], "look");
  clock.sleep(600000);
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [status(FIRST_OF_ONE), ...afterLook("upload")]);
});

lineTest("no prompt before the paste keeps every image", function (world, line, clock) {
  world.uploads = [];
  line.pasteImages([A, B]);
  clock.advance(100);
  world.show(NO_PROMPT);
  world.uploads!.shift()!();
  clock.advance(10000);
  assert.deepStrictEqual(world.take(), [
    UPLOADING,
    "upload a",
    WAITING,
    LOOKING,
    ...stopped("a b", SENTENCES.noPrompt),
    "idle",
  ]);
});

lineTest("the reading compared with is the one right before the paste", function (world, line, clock) {
  world.uploads = [];
  world.type("old");
  line.pasteImages([A]);
  clock.advance(100);
  world.type("", "new ");
  world.uploads!.shift()!();
  clock.advance(100 + 40);
  assert.deepStrictEqual(world.take(), [UPLOADING, "upload a", WAITING, "paste a", "taken a"]);
});

lineTest("readings that agree after a redraw", function (world, line, clock) {
  world.screen = NO_PROMPT;
  line.pasteImages([A]);
  clock.advance(50);
  world.type("", "");
  clock.advance(149);
  assert.deepStrictEqual(world.take(), [UPLOADING]);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), ["upload a", WAITING]);
});

lineTest("typed on behind the label within the 500 ms", function (world, line, clock) {
  world.send([A], "look");
  clock.advance(TO_PASTE + 40);
  line.wrote();
  world.type(" and");
  world.take();
  clock.advance(500);
  assert.deepStrictEqual(world.take(), ["message look", "sent", ...DONE]);
});

lineTest("the prompt submitted within the 500 ms, a message still to write", function (world, line, clock) {
  world.send([A], "look");
  clock.advance(TO_PASTE + 40);
  world.type("", "");
  world.take();
  clock.advance(599);
  assert.deepStrictEqual(world.take(), []);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), [status(SENTENCES.promptChanged), "not sent", "idle"]);
});

lineTest("the prompt submitted within the 500 ms, an image still to paste", function (world, line, clock) {
  line.pasteImages([A, B]);
  clock.advance(TO_PASTE + 40);
  world.type("", "");
  world.take();
  clock.advance(600);
  assert.deepStrictEqual(world.take(), [...stopped("b", SENTENCES.promptChanged), "idle"]);
});

lineTest("the prompt submitted within the 500 ms, nothing still to write", function (world, line, clock) {
  line.pasteImages([A]);
  clock.advance(TO_PASTE + 40);
  world.type("", "");
  world.take();
  clock.advance(500);
  assert.deepStrictEqual(world.take(), DONE);
});

lineTest("a second look that fails once and holds 100 ms later", function (world, line, clock) {
  world.send([A], "look");
  clock.advance(TO_PASTE + 40 + 499);
  world.take();
  const whole = world.screen;
  world.show({ ...whole, cursor: [0, 1] });
  clock.advance(1);
  world.show(whole);
  clock.advance(99);
  assert.deepStrictEqual(world.take(), []);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), ["message look", "sent", ...DONE]);
});

for (const readiness of UNREADABLE) {
  lineTest("a second look waits out " + readiness, function (world, line, clock) {
    world.send([A], "look");
    clock.advance(TO_PASTE + 40);
    world.ready(readiness);
    world.take();
    clock.advance(3000);
    assert.deepStrictEqual(world.take(), []);
    world.ready("ready");
    assert.deepStrictEqual(world.take(), ["message look", "sent", ...DONE]);
  });

  lineTest("a label is looked for only after " + readiness, function (world, line, clock) {
    world.labelAfter = null;
    line.pasteImages([A]);
    clock.advance(TO_PASTE);
    world.ready(readiness);
    world.showLabel();
    clock.advance(5000);
    assert.deepStrictEqual(world.take(), [UPLOADING, "upload a", WAITING, "paste a"]);
    world.ready("ready");
    assert.deepStrictEqual(world.take(), ["taken a"]);
  });

  lineTest("a late label is looked for only after " + readiness, function (world) {
    missOne(world);
    world.ready(readiness);
    world.showLabel();
    assert.deepStrictEqual(world.take(), []);
    world.ready("ready");
    assert.deepStrictEqual(world.take(), ["taken a", status(SENTENCES.lateLabel)]);
  });
}

/* Everything that arrives as an interruption, as the page and the session go through it. */
const INTERRUPTIONS: Record<string, (world: World) => void> = {
  "a disconnect and reconnect": function (world) {
    world.readiness = "disconnected";
    world.line.interrupted();
    world.ready("ready");
  },
  "the screen sent anew": function (world) {
    const screen = world.screen;
    world.screen = { cols: 200, cursor: [0, 0], rows: [], shaded: [] };
    world.line.interrupted();
    world.show(screen);
  },
  "a resize": function (world) {
    world.screen = { ...world.screen, cols: 120 };
    world.line.interrupted();
    world.line.changed();
  },
};

for (const [name, interrupt] of Object.entries(INTERRUPTIONS)) {
  for (const [rest, text, call] of [
    ["a message", "look", "message look"],
    ["Enter", "", "enter"],
  ]) {
    lineTest(name + " within the 500 ms, " + rest + " still to write", function (world, line, clock) {
      world.send([A], text);
      clock.advance(TO_PASTE + 40 + 100);
      world.take();
      interrupt(world);
      clock.advance(399);
      assert.deepStrictEqual(world.take(), []);
      clock.advance(1);
      assert.deepStrictEqual(world.take(), [call, "sent", ...DONE]);

      world.send([B], text);
      clock.advance(60000);
      assert.deepStrictEqual(world.take().slice(1), [
        "upload b",
        WAITING,
        "paste b",
        "taken b",
        call,
        "sent",
        ...DONE,
      ]);
    });
  }

  lineTest(name + " within the 500 ms, an image still to paste", function (world, line, clock) {
    world.send([A, B, C], "look");
    clock.advance(TO_PASTE + 40 + 100);
    world.take();
    interrupt(world);
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), [
      status("Uploading image 2 of 3…"),
      "upload b",
      WAITING,
      "paste b",
      "taken b",
      status("Uploading image 3 of 3…"),
      "upload c",
      WAITING,
      "paste c",
      "taken c",
      "message look",
      "sent",
      ...DONE,
    ]);
  });

  lineTest(name + " within the 500 ms, nothing still to write", function (world, line, clock) {
    line.pasteImages([A]);
    clock.advance(TO_PASTE + 40 + 100);
    world.take();
    interrupt(world);
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), DONE);
  });

  lineTest(name + " while reading for the second image", function (world, line, clock) {
    world.send([A, B], "look");
    clock.advance(TO_PASTE + 40 + 500 + 50);
    world.take();
    interrupt(world);
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), [
      "upload b",
      WAITING,
      "paste b",
      "taken b",
      "message look",
      "sent",
      ...DONE,
    ]);
  });

  lineTest(name + " while reading for the first image", function (world, line, clock) {
    line.pasteImages([A]);
    clock.advance(50);
    interrupt(world);
    clock.advance(99);
    assert.deepStrictEqual(world.take(), [UPLOADING]);
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), ["upload a", WAITING, "paste a", "taken a", ...DONE]);
  });
}

for (const look of ["upload", "paste"]) {
  for (const [name, interrupt] of Object.entries(INTERRUPTIONS)) {
    lineTest(name + " in the look before the " + look, function (world, line, clock) {
      beginLook(world, look, () => {});
      clock.advance(50);
      interrupt(world);
      clock.advance(99);
      assert.deepStrictEqual(world.take(), []);
      clock.advance(60000);
      assert.deepStrictEqual(world.take(), afterLook(look));
    });
  }

  lineTest("an interruption gives the look before the " + look + " no more time", function (world, line, clock) {
    beginLook(world, look, () => {});
    clock.advance(50);
    world.ready("disconnected");
    line.interrupted();
    clock.advance(9949);
    assert.deepStrictEqual(world.take(), [LOOKING]);
    clock.advance(1);
    assert.deepStrictEqual(world.take(), [
      ...stopped("a", SENTENCES.notConnected),
      "not sent",
      "idle",
    ]);
  });

  lineTest("interruptions that go on do not prolong the look before the " + look, function (world, line, clock) {
    beginLook(world, look, () => {});
    for (let i = 0; i < 160; i++) {
      world.type("x");
      if (i % 4 === 0) line.interrupted();
      clock.advance(75);
    }
    assert.deepStrictEqual(world.take(), [
      LOOKING,
      ...stopped("a", SENTENCES.unsteady),
      "not sent",
      "idle",
    ]);
  });
}

lineTest("an interruption before the paste holds the prompt anew", function (world, line, clock) {
  beginLook(world, "paste", () => {});
  clock.advance(50);
  world.log.length = 0;
  line.interrupted();
  assert.deepStrictEqual(world.log, ["hold"]);
});

lineTest("an interruption while the second look is repeated", function (world, line, clock) {
  world.send([A], "look");
  clock.advance(TO_PASTE + 40);
  world.type("", "");
  clock.advance(550);
  world.take();
  line.interrupted();
  clock.advance(9949);
  assert.deepStrictEqual(world.take(), []);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), [status(SENTENCES.promptChanged), "not sent", "idle"]);
});

lineTest("a text right after an interruption within the 500 ms waits them out", function (world, line, clock) {
  line.pasteImages([A]);
  clock.advance(TO_PASTE + 40 + 100);
  line.interrupted();
  world.take();
  assert.strictEqual(line.isBusy(), true);
  world.send([], "look");
  clock.advance(399);
  assert.deepStrictEqual(world.take(), []);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), ["message look", "sent", ...DONE]);
});

lineTest("a second Send during an interrupted wait for a label does nothing", function (world, line, clock) {
  world.labelAfter = null;
  world.send([A], "look");
  clock.advance(TO_PASTE + 1000);
  line.interrupted();
  world.take();
  world.send([A], "look");
  assert.strictEqual(line.isSending(), true);
  /* The time from the interruption to the next look does not count. */
  clock.advance(9249);
  assert.deepStrictEqual(world.take(), []);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), [
    ...stopped("a", SENTENCES.noLabel, SENTENCES.noLabelInSend),
    "not sent",
    "idle",
  ]);
});

lineTest("the label shows after an interruption and a second Send", function (world, line, clock) {
  world.labelAfter = null;
  world.send([A], "look");
  clock.advance(TO_PASTE + 1000);
  line.interrupted();
  world.send([A], "look");
  world.take();
  world.showLabel();
  clock.advance(500);
  assert.deepStrictEqual(world.take(), ["taken a", "message look", "sent", ...DONE]);
});

for (const [readiness, reason] of [
  ["wait", SENTENCES.unsteady],
  ["disconnected", SENTENCES.notConnected],
] satisfies [Readiness, string][]) {
  lineTest("a text that waited is not written while the page says " + readiness, function (world, line, clock) {
    const ended = line.page.ended;
    line.page.ended = function (sent) {
      line.page.ended = ended;
      ended(sent);
      world.send([], "more");
    };
    world.readiness = readiness;
    world.send([], "look");
    assert.deepStrictEqual(world.take(), ["message look", "sent", WAITING]);
    clock.advance(9999);
    assert.deepStrictEqual(world.take(), []);
    clock.advance(1);
    assert.deepStrictEqual(world.take(), [status(reason), "not sent", "idle"]);
  });

  lineTest("a second look at a screen that stays at " + readiness, function (world, line, clock) {
    world.send([A], "look");
    clock.advance(TO_PASTE + 40);
    world.ready(readiness);
    world.take();
    clock.advance(500 + 10000);
    assert.deepStrictEqual(world.take(), [status(SENTENCES.promptChanged), "not sent", "idle"]);
  });
}

lineTest("a first reading before the snapshot", function (world, line, clock) {
  world.readiness = "wait";
  world.screen = { cols: 80, cursor: [0, 0], rows: [], shaded: [] };
  line.pasteImages([A]);
  clock.advance(300);
  line.interrupted();
  world.screen = promptScreen("");
  world.ready("ready");
  clock.advance(TO_PASTE);
  assert.deepStrictEqual(world.take(), [UPLOADING, "upload a", WAITING, "paste a"]);
});

lineTest("a reading from before an interruption counts for nothing", function (world, line, clock) {
  line.pasteImages([A]);
  clock.advance(50);
  line.interrupted();
  clock.advance(50);
  assert.deepStrictEqual(world.take(), [UPLOADING]);
  clock.advance(100);
  assert.deepStrictEqual(world.take(), ["upload a", WAITING]);
});

lineTest("the snapshot sent again with the label in it", function (world, line, clock) {
  world.labelAfter = null;
  line.pasteImages([A]);
  clock.advance(TO_PASTE + 20);
  world.take();
  line.interrupted();
  assert.deepStrictEqual(world.take(), []);
  world.showLabel();
  assert.deepStrictEqual(world.take(), ["taken a"]);
});

lineTest("a resize during the wait for the second image's label", function (world, line, clock) {
  world.send([A, B, C], "look");
  clock.advance(TO_PASTE + 40 + 500);
  world.labelAfter = null;
  clock.advance(TO_PASTE);
  world.take();
  line.interrupted();
  world.showLabel();
  world.labelAfter = 40;
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    "taken b",
    status("Uploading image 3 of 3…"),
    "upload c",
    WAITING,
    "paste c",
    "taken c",
    "message look",
    "sent",
    ...DONE,
  ]);
});

for (const [name, interrupt] of Object.entries(INTERRUPTIONS)) {
  lineTest(name + " during the upload", function (world, line, clock) {
    world.uploads = [];
    world.send([A], "look");
    clock.advance(100);
    world.take();
    interrupt(world);
    clock.advance(5000);
    assert.deepStrictEqual(world.take(), []);
    world.uploads!.shift()!();
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), [WAITING, ...afterLook("paste")]);
  });

  lineTest(name + " during the upload of the second image", function (world, line, clock) {
    world.send([A, B], "look");
    clock.advance(TO_PASTE + 40 + 500);
    world.uploads = [];
    clock.advance(100);
    world.take();
    interrupt(world);
    world.uploads!.shift()!();
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), [
      WAITING,
      "paste b",
      "taken b",
      "message look",
      "sent",
      ...DONE,
    ]);
  });
}

lineTest("a disconnect and reconnect during the wait for a label", function (world, line, clock) {
  world.labelAfter = null;
  line.pasteImages([A]);
  clock.advance(TO_PASTE + 100);
  world.ready("wait");
  line.interrupted();
  line.pasteImages([B]);
  world.take();
  clock.advance(1000);
  assert.deepStrictEqual(world.take(), []);
  world.readiness = "ready";
  world.showLabel();
  world.labelAfter = 40;
  clock.advance(500 + TO_PASTE + 40 + 500);
  assert.deepStrictEqual(world.take(), [
    "taken a",
    UPLOADING,
    "upload b",
    WAITING,
    "paste b",
    "taken b",
    ...DONE,
  ]);
});

const DROPS: [string, (world: World) => void, string?][] = [
  ["waiting for the terminal", (world) => world.ready("wait")],
  ["reading", (world) => world.clock.advance(50)],
  ["uploading", (world) => world.clock.advance(100)],
  [
    "about to paste",
    function (world) {
      world.clock.advance(100);
      world.uploads!.shift()!();
      world.clock.advance(50);
    },
  ],
  [
    "waiting for the label",
    function (world) {
      world.clock.advance(100);
      world.uploads!.shift()!();
      world.clock.advance(100);
    },
    SENTENCES.couldNotCheck,
  ],
];
for (const [name, reach, reason = null] of DROPS) {
  lineTest("dropped while " + name, function (world, line, clock) {
    world.uploads = [];
    world.send([A, B], "look");
    reach(world);
    world.take();
    const dropped = line.drop();
    assert.deepStrictEqual(
      dropped.images.map((image) => image.image),
      ["a", "b"],
    );
    assert.strictEqual(dropped.reason, reason);
    assert.deepStrictEqual(world.cancelled, name === "uploading" ? ["a"] : []);
    assert.strictEqual(line.isBusy(), false);
    assert.strictEqual(line.isSending(), false);
    world.uploads!.forEach((answer) => answer());
    world.ready("ready");
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), []);
  });
}

lineTest("an image dropped while its label is awaited is kept as failed", function (world, line, clock) {
  const pending = new PendingImages<string>();
  pending.add([A.image, B.image]);
  world.labelAfter = null;
  line.send(pending.list(), "look");
  clock.advance(TO_PASTE);
  const dropped = line.drop();
  pending.keep(dropped.images, dropped.reason);
  assert.deepStrictEqual(
    pending.list().map((entry) => [entry.image, entry.state, entry.reason]),
    [
      ["a", "failed", SENTENCES.couldNotCheck],
      ["b", "waiting", null],
    ],
  );
  assert.strictEqual(pending.warnBeforeSend(), true);
});

lineTest("dropped after the label", function (world, line, clock) {
  world.send([A, B], "look");
  clock.advance(TO_PASTE + 40);
  world.take();
  const dropped = line.drop();
  assert.deepStrictEqual(
    dropped.images.map((image) => image.image),
    ["b"],
  );
  assert.strictEqual(dropped.reason, null);
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), []);
});

lineTest("dropped after an interrupted wait for a label", function (world, line, clock) {
  world.labelAfter = null;
  line.pasteImages([A]);
  clock.advance(TO_PASTE + 100);
  line.interrupted();
  world.take();
  assert.deepStrictEqual(line.drop(), { images: [A], reason: SENTENCES.couldNotCheck });
  world.showLabel();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), []);
});

lineTest("an image given after a drop is announced again", function (world, line) {
  line.pasteImages([A]);
  line.drop();
  world.take();
  line.pasteImages([B]);
  assert.deepStrictEqual(world.take(), [UPLOADING]);
});

lineTest("dropped when idle", function (world, line) {
  assert.deepStrictEqual(line.drop(), { images: [], reason: null });
  assert.deepStrictEqual(world.take(), []);
});

const REFUSAL = "the session does not answer";

for (const [refused, kept, sentence] of [
  ["a", "a b c", REFUSAL],
  ["b", "b c", stoppedSendSentence(1, REFUSAL)],
  ["c", "c", stoppedSendSentence(2, REFUSAL)],
]) {
  lineTest("a refusal of image " + refused + " of a Send", function (world, line, clock) {
    world.refusals[refused] = REFUSAL;
    world.send([A, B, C], "look");
    clock.advance(60000);
    const calls = world.take();
    assert.deepStrictEqual(calls.slice(calls.indexOf("upload " + refused)), [
      "upload " + refused,
      ...stopped(kept, REFUSAL, sentence),
      "not sent",
      "idle",
    ]);
  });
}

lineTest("a refusal of a pasted image", function (world, line, clock) {
  world.refusals.a = REFUSAL;
  line.pasteImages([A, B]);
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    UPLOADING,
    "upload a",
    ...stopped("a b", REFUSAL),
    "idle",
  ]);
});

lineTest("bracketed paste off", function (world, line, clock) {
  world.readiness = "noPaste";
  world.send([A], "look");
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    status("Uploading image 1 of 1…"),
    ...stopped("a", SENTENCES.noPaste),
    "not sent",
    "idle",
  ]);
});

lineTest("bracketed paste switched off during the upload", function (world, line, clock) {
  world.uploads = [];
  line.pasteImages([A]);
  clock.advance(100);
  world.readiness = "noPaste";
  world.uploads!.shift()!();
  assert.deepStrictEqual(world.take(), [
    UPLOADING,
    "upload a",
    WAITING,
    ...stopped("a", SENTENCES.noPaste),
    "idle",
  ]);
});

lineTest("a Send of three images", function (world, line, clock) {
  world.send([A, B, C], "look");
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    status("Uploading image 1 of 3…"),
    "upload a",
    WAITING,
    "paste a",
    "taken a",
    status("Uploading image 2 of 3…"),
    "upload b",
    WAITING,
    "paste b",
    "taken b",
    status("Uploading image 3 of 3…"),
    "upload c",
    WAITING,
    "paste c",
    "taken c",
    "message look",
    "sent",
    ...DONE,
  ]);
});

lineTest("a Send without text ends with Enter", function (world, line, clock) {
  world.send([A], "");
  clock.advance(TO_PASTE + 40 + 499);
  assert.deepStrictEqual(world.take().slice(4), ["taken a"]);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), ["enter", "sent", ...DONE]);
});

lineTest("a Send with nothing in it", function (world, line, clock) {
  world.send([], "");
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), []);
});

lineTest("a Send with text only and an idle line", function (world) {
  world.send([], "look");
  assert.deepStrictEqual(world.take(), ["message look", "sent", "idle"]);
  assert.strictEqual(world.reads, 0);
});

lineTest("a Send with text only while an image is on its way", function (world, line, clock) {
  line.pasteImages([A]);
  clock.advance(TO_PASTE);
  world.send([], "look");
  assert.strictEqual(line.isSending(), true);
  clock.advance(40 + 499);
  assert.deepStrictEqual(world.take(), [UPLOADING, "upload a", WAITING, "paste a", "taken a"]);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), ["message look", "sent", ...DONE]);
});

lineTest("a Send with text only behind an image that gets no label", function (world, line, clock) {
  world.labelAfter = null;
  line.pasteImages([A]);
  world.send([], "look");
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    UPLOADING,
    "upload a",
    WAITING,
    "paste a",
    ...stopped("a", SENTENCES.noLabel, SENTENCES.noLabel + " " + SENTENCES.messageKept),
    "not sent",
    "idle",
  ]);
});

lineTest("two pasted images of which the first gets no label", function (world, line, clock) {
  world.labelAfter = null;
  line.pasteImages([A, B]);
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    UPLOADING,
    "upload a",
    WAITING,
    "paste a",
    ...stopped("a b", SENTENCES.noLabel),
    "idle",
  ]);
});

lineTest("images pasted during a Send", function (world, line, clock) {
  world.send([A], "look");
  clock.advance(TO_PASTE);
  line.pasteImages([B, C]);
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    status("Uploading image 1 of 1…"),
    "upload a",
    WAITING,
    "paste a",
    "taken a",
    "message look",
    "sent",
    UPLOADING,
    "upload b",
    WAITING,
    "paste b",
    "taken b",
    UPLOADING,
    "upload c",
    WAITING,
    "paste c",
    "taken c",
    ...DONE,
  ]);
});

lineTest("images pasted during a Send that stops", function (world, line, clock) {
  world.refusals.b = REFUSAL;
  world.send([A, B, C], "look");
  line.pasteImages([D]);
  clock.advance(60000);
  assert.deepStrictEqual(world.take().slice(-4), [
    ...stopped("b c d", REFUSAL, stoppedSendSentence(1, REFUSAL)),
    "not sent",
    "idle",
  ]);
});

lineTest("a second Send while one is in the line does nothing", function (world, line, clock) {
  world.send([A], "look");
  line.send([B], "again");
  clock.advance(60000);
  assert.deepStrictEqual(world.take().slice(1), [
    "upload a",
    WAITING,
    "paste a",
    "taken a",
    "message look",
    "sent",
    ...DONE,
  ]);
});

lineTest("a second Send after one that stopped", function (world, line, clock) {
  world.refusals.b = REFUSAL;
  world.send([A, B], "look");
  clock.advance(60000);
  world.take();
  world.refusals = {};
  world.send([B], "look");
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    status("Uploading image 1 of 1…"),
    "upload b",
    WAITING,
    "paste b",
    "taken b",
    "message look",
    "sent",
    ...DONE,
  ]);
});

lineTest("a timer that fires ten minutes late with the label there", function (world, line, clock) {
  world.labelAfter = null;
  world.send([A], "look");
  clock.advance(TO_PASTE);
  world.take();
  world.screen = promptScreen("[Image #1]");
  clock.sleep(600000);
  assert.deepStrictEqual(world.take(), ["taken a"]);
  clock.advance(500);
  assert.deepStrictEqual(world.take(), ["message look", "sent", ...DONE]);
});

lineTest("the page drops the line when the Send has ended", function (world, line, clock) {
  const ended = line.page.ended;
  line.page.ended = function (sent) {
    ended(sent);
    line.drop();
  };
  world.send([A], "look");
  line.pasteImages([B]);
  clock.advance(60000);
  assert.deepStrictEqual(world.take().slice(-2), ["message look", "sent"]);
});

lineTest("the prompt is held from before the first paste to after the message", function (world, line, clock) {
  world.uploads = [];
  world.send([A], "look");
  clock.advance(5000);
  assert.strictEqual(count(world, "hold"), 0);
  world.uploads!.shift()!();
  assert.deepStrictEqual(world.log.slice(-2), ["hold", WAITING]);
  const reads = world.reads;
  clock.advance(60000);
  assert.ok(world.reads > reads);
  assert.deepStrictEqual(turns(world), [
    status("Uploading image 1 of 1…"),
    "upload a",
    "hold",
    WAITING,
    "hold",
    "paste a",
    "hold",
    "taken a",
    "hold",
    "message look",
    "sent",
    "release",
    status(null),
    "idle",
  ]);
});

lineTest("the hold is renewed for each further step", function (world, line, clock) {
  world.uploads = [];
  world.send([A, B], "");
  clock.advance(100);
  world.uploads!.shift()!();
  clock.advance(100 + 40 + 499);
  world.log.length = 0;
  clock.advance(1);
  assert.deepStrictEqual(turns(world), ["hold", status("Uploading image 2 of 2…")]);
  clock.advance(100);
  assert.deepStrictEqual(world.log.slice(-2), ["hold", "upload b"]);
  world.log.length = 0;
  world.uploads!.shift()!();
  clock.advance(60000);
  assert.deepStrictEqual(turns(world), [
    "hold",
    WAITING,
    "hold",
    "paste b",
    "hold",
    "taken b",
    "hold",
    "enter",
    "sent",
    "release",
    status(null),
    "idle",
  ]);
});

lineTest("images appended while the line runs are held until the last", function (world, line, clock) {
  world.send([A], "look");
  clock.advance(TO_PASTE);
  line.pasteImages([B]);
  clock.advance(60000);
  assert.strictEqual(count(world, "release"), 1);
  assert.deepStrictEqual(world.log.slice(-3), ["release", ...DONE]);
});

lineTest("a Send with text only holds nothing", function (world, line, clock) {
  world.send([], "look");
  clock.advance(60000);
  assert.strictEqual(count(world, "hold") + count(world, "release"), 0);
});

lineTest("a second line holds and releases anew", function (world, line, clock) {
  line.pasteImages([A]);
  clock.advance(60000);
  line.pasteImages([B]);
  clock.advance(60000);
  assert.strictEqual(count(world, "release"), 2);
});

lineTest("a line dropped during the first upload never held", function (world, line, clock) {
  world.uploads = [];
  world.send([A], "look");
  clock.advance(100);
  line.drop();
  world.uploads!.shift()!();
  clock.advance(60000);
  assert.strictEqual(count(world, "hold") + count(world, "release"), 0);
});

for (const [name, end, held] of [
  ["interrupted during the next upload", (world, line) => line.interrupted(), true],
  ["dropped during the next upload", (world, line) => line.drop(), false],
  ["refused the next image", (world) => world.uploads!.shift()!(), false],
] satisfies [string, (world: World, line: World["line"]) => void, boolean][]) {
  lineTest("a line " + name + " releases once", function (world, line, clock) {
    world.uploads = [];
    world.refusals.b = REFUSAL;
    world.send([A, B], "look");
    clock.advance(100);
    world.uploads!.shift()!();
    clock.advance(100 + 40 + 500 + 100);
    assert.strictEqual(world.held, true);
    end(world, line);
    assert.strictEqual(world.held, held);
    world.uploads!.forEach((answer) => answer());
    line.drop();
    line.interrupted();
    clock.advance(60000);
    assert.strictEqual(count(world, "release"), 1);
  });
}

/* What happens to the line, and whether it still holds the prompt after it. */
type LineEvent = [string, (line: World["line"]) => void, boolean];
const INTERRUPT: LineEvent = ["interrupted", (line) => line.interrupted(), true];
const DROP: LineEvent = ["dropped", (line) => line.drop(), false];
for (const [name, after, events] of [
  ["reading for the paste", 100, [DROP]],
  ["waiting for the label", 100 + 100, [INTERRUPT, DROP]],
  ["pausing after the label", 100 + 100 + 40, [INTERRUPT, DROP]],
] satisfies [string, number, LineEvent[]][]) {
  for (const [how, happen, held] of events) {
    lineTest("a line " + how + " while " + name + " releases once", function (world, line, clock) {
      world.send([A, B], "look");
      clock.advance(after);
      assert.strictEqual(world.held, true);
      happen(line);
      assert.strictEqual(world.held, held);
      clock.advance(60000);
      assert.strictEqual(count(world, "release"), 1);
    });
  }
}

lineTest("a line that gets no label releases once", function (world, line, clock) {
  world.labelAfter = null;
  world.send([A], "look");
  clock.advance(60000);
  assert.strictEqual(count(world, "release"), 1);
});

lineTest("a label that shows late holds again for the message that waits", function (world, line, clock) {
  world.labelAfter = null;
  world.send([A], "look");
  clock.advance(TO_PASTE + 10000);
  world.send([A], "look");
  assert.strictEqual(world.held, false);
  world.log.length = 0;
  world.showLabel();
  clock.advance(500);
  assert.deepStrictEqual(turns(world), [
    "hold",
    "taken a",
    status(SENTENCES.lateLabel),
    "hold",
    "message look",
    "sent",
    "release",
    "idle",
  ]);
});

lineTest("a label that shows late with nothing to write holds nothing", function (world, line, clock) {
  missOne(world);
  world.log.length = 0;
  world.showLabel();
  clock.advance(60000);
  assert.strictEqual(count(world, "hold") + count(world, "release"), 0);
});

/* The recorded case `name`, with the line's image pasted and its label shown. */
function takeRecorded(world: World, name: string) {
  const { before, after } = labelCase(name);
  world.labelAfter = null;
  world.screen = before;
  world.clock.advance(TO_PASTE);
  world.show(after);
}

const LIST_IN_VIEW =
  "an image pasted while the agent list has the focus in a subagent's view";
const LIST_IN_MAIN = "an image pasted while the agent list has the focus in the main view";

for (const name of [LIST_IN_VIEW, LIST_IN_MAIN]) {
  lineTest("no Enter: " + name, function (world, line, clock) {
    world.screen = labelCase(name).before;
    world.send([A], "");
    takeRecorded(world, name);
    world.take();
    clock.advance(500);
    assert.deepStrictEqual(world.take(), [status(SENTENCES.inAgentList), "not sent", "idle"]);
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), []);
  });

  lineTest("a message all the same: " + name, function (world, line, clock) {
    world.screen = labelCase(name).before;
    world.send([A], "look");
    takeRecorded(world, name);
    world.take();
    clock.advance(500);
    assert.deepStrictEqual(world.take().slice(0, 2), ["message look", "sent"]);
  });
}

lineTest("an image into a subagent's view ends as one into the main prompt does", function (world, line, clock) {
  for (const name of [
    "a label in an empty prompt, older labels printed above",
    "an image pasted into the empty prompt of a subagent's view",
  ]) {
    world.screen = labelCase(name).before;
    line.pasteImages([A]);
    takeRecorded(world, name);
    assert.deepStrictEqual(world.take(), [UPLOADING, "upload a", WAITING, "paste a", "taken a"]);
    clock.advance(500);
    assert.deepStrictEqual(world.take(), DONE);
  }
});

for (const [name, interrupt] of Object.entries(INTERRUPTIONS)) {
  lineTest(name + " during a Send's wait for a label", function (world, line, clock) {
    world.labelAfter = 3000;
    world.send([A], "look");
    clock.advance(TO_PASTE + 1000);
    world.take();
    interrupt(world);
    clock.advance(2000 + 500);
    assert.deepStrictEqual(world.take(), ["taken a", "message look", "sent", ...DONE]);
  });

  lineTest(name + " while looking for the second image's paste", function (world, line, clock) {
    world.uploads = [];
    world.send([A, B], "look");
    clock.advance(100);
    world.uploads.shift()!();
    clock.advance(100 + 40 + 500 + 100);
    world.uploads.shift()!();
    clock.advance(50);
    world.take();
    interrupt(world);
    clock.advance(99);
    assert.deepStrictEqual(world.take(), []);
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), ["paste b", "taken b", "message look", "sent", ...DONE]);
  });
}

/* Brings a Send of A and B, with A in the prompt, to a place where the line still has to write. */
const BEFORE_A_WRITE: Record<string, (world: World) => void> = {
  "in the pause after a label": (world) => world.clock.advance(100),
  "before the second image's upload": (world) => world.clock.advance(500 + 50),
  "during the second image's upload": (world) => world.clock.advance(500 + 100),
  "before the second image's paste": function (world) {
    world.clock.advance(500 + 100);
    world.uploads!.shift()!();
    world.clock.advance(50);
  },
};

function reachWrite(world: World, reach: (world: World) => void) {
  world.uploads = [];
  world.send([A, B], "look");
  world.clock.advance(100);
  world.uploads.shift()!();
  world.clock.advance(100 + 40);
  reach(world);
  world.take();
}

for (const [place, reach] of Object.entries(BEFORE_A_WRITE)) {
  lineTest("the prompt changed during an interruption " + place, function (world, line, clock) {
    reachWrite(world, reach);
    const written = world.writes.length;
    world.readiness = "disconnected";
    line.interrupted();
    world.prompt = "something else";
    world.screen = promptScreen(world.prompt);
    world.ready("ready");
    world.uploads!.forEach((answer) => answer());
    clock.advance(60000);
    assert.strictEqual(world.writes.length, written);
    assert.deepStrictEqual(world.take().slice(-4), [
      ...stopped("b", SENTENCES.promptChanged),
      "not sent",
      "idle",
    ]);
  });

  lineTest("the prompt back 3 seconds after an interruption " + place, function (world, line, clock) {
    reachWrite(world, reach);
    const screen = world.screen;
    line.interrupted();
    world.show(promptScreen(""));
    const written = world.writes.length;
    world.uploads!.splice(0).forEach((answer) => answer());
    clock.advance(3000);
    assert.strictEqual(world.writes.length, written);
    world.uploads = null;
    world.show(screen);
    clock.advance(60000);
    assert.deepStrictEqual(world.take().slice(-6), [
      "paste b",
      "taken b",
      "message look",
      "sent",
      ...DONE,
    ]);
  });

  lineTest("each interruption " + place + " renews the hold", function (world, line) {
    reachWrite(world, reach);
    world.log.length = 0;
    line.interrupted();
    line.interrupted();
    assert.deepStrictEqual(world.log, ["hold", "hold"]);
  });
}

lineTest("each interruption of the wait for a label renews the hold", function (world, line, clock) {
  world.labelAfter = null;
  world.send([A], "look");
  clock.advance(TO_PASTE);
  world.log.length = 0;
  line.interrupted();
  line.interrupted();
  assert.deepStrictEqual(world.log, ["hold", "hold"]);
});

for (const readiness of UNREADABLE) {
  lineTest("a wait for a label does not count the time at " + readiness, function (world, line, clock) {
    world.labelAfter = null;
    line.pasteImages([A]);
    clock.advance(TO_PASTE);
    world.ready(readiness);
    clock.advance(30000);
    world.take();
    world.ready("ready");
    clock.advance(9999);
    assert.deepStrictEqual(world.take(), []);
    clock.advance(1);
    assert.deepStrictEqual(world.take(), [...stopped("a", SENTENCES.noLabel), "idle"]);
  });

  lineTest("a wait for a label that stays at " + readiness + " ends after 60 seconds", function (world, line, clock) {
    world.labelAfter = null;
    world.send([A, B], "look");
    clock.advance(TO_PASTE);
    world.ready(readiness);
    world.take();
    clock.advance(59999);
    assert.deepStrictEqual(world.take(), []);
    clock.advance(1);
    assert.deepStrictEqual(world.take(), [
      ...stopped("a b", SENTENCES.couldNotCheck, SENTENCES.couldNotCheckInSend),
      "not sent",
      "idle",
    ]);
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), [status(SENTENCES.stillNotConfirmed)]);
    assert.strictEqual(clock.pending(), 0);
  });
}

lineTest("of the sleep of a page one second counts as waiting for a label", function (world, line, clock) {
  world.labelAfter = null;
  line.pasteImages([A]);
  clock.advance(TO_PASTE);
  world.take();
  clock.sleep(40000);
  clock.advance(8999);
  assert.deepStrictEqual(world.take(), []);
  clock.advance(1);
  assert.deepStrictEqual(world.take(), [...stopped("a", SENTENCES.noLabel), "idle"]);
});

lineTest("the board could not check the second image of a Send", function (world, line, clock) {
  world.send([A, B], "look");
  clock.advance(TO_PASTE + 40 + 500);
  world.labelAfter = null;
  clock.advance(TO_PASTE);
  world.take();
  world.ready("disconnected");
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    ...stopped("b", SENTENCES.couldNotCheck, stoppedSendSentence(1, SENTENCES.couldNotCheck)),
    "not sent",
    "idle",
  ]);
});

lineTest("a question out of view after an interruption, an image in the prompt already", function (world, line, clock) {
  reachWrite(world, BEFORE_A_WRITE["before the second image's paste"]);
  line.interrupted();
  world.show(QUESTION_OUT_OF_VIEW);
  clock.advance(60000);
  const reason = SENTENCES.questionBeforePaste;
  assert.deepStrictEqual(world.take(), [
    LOOKING,
    ...stopped("b", reason, stoppedSendSentence(1, reason)),
    "not sent",
    "idle",
  ]);
});

/* Pastes the next image of the line, whose label does not show because a question comes up out of
   view, and lets the wait end. */
function askAfterPaste(world: World) {
  world.labelAfter = null;
  world.clock.advance(TO_PASTE);
  world.show(QUESTION_OUT_OF_VIEW);
  world.take();
  world.clock.advance(10000);
}

lineTest("a question out of view after the paste of an image", function (world, line) {
  line.pasteImages([A]);
  askAfterPaste(world);
  assert.deepStrictEqual(world.take(), [...stopped("a", SENTENCES.questionAfterPaste), "idle"]);
});

lineTest("a question out of view after a Send's paste, then answered", function (world, line, clock) {
  world.send([A], "look");
  askAfterPaste(world);
  assert.deepStrictEqual(world.take(), [
    ...stopped("a", SENTENCES.questionAfterPaste, SENTENCES.questionAfterPasteInSend),
    "not sent",
    "idle",
  ]);
  line.wrote();
  world.showLabel();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), ["taken a", status(SENTENCES.lateLabel), "idle"]);
});

lineTest("a question out of view after the paste of a Send's second image", function (world, line, clock) {
  world.send([A, B], "look");
  clock.advance(TO_PASTE + 40 + 500);
  askAfterPaste(world);
  const reason = SENTENCES.questionAfterPaste;
  assert.deepStrictEqual(world.take(), [
    ...stopped("b", reason, stoppedSendSentence(1, reason)),
    "not sent",
    "idle",
  ]);
});

lineTest("a question that is gone when the wait for a label ends is not named", function (world, line, clock) {
  world.labelAfter = null;
  line.pasteImages([A]);
  clock.advance(TO_PASTE);
  world.show(QUESTION_OUT_OF_VIEW);
  clock.advance(5000);
  world.type("", "");
  world.take();
  clock.advance(5000);
  assert.deepStrictEqual(world.take(), [...stopped("a", SENTENCES.noLabel), "idle"]);
});

lineTest("a Send in a terminal too low for the prompt asks for room and goes on in it", function (world, line, clock) {
  world.screen = TOO_LOW;
  world.send([A], "look");
  clock.advance(500);
  assert.ok(world.roomAsked > 0);
  world.ready("wait");
  clock.advance(500);
  world.take();
  world.readiness = "ready";
  world.type("", "");
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [status(FIRST_OF_ONE), ...afterLook("upload")]);
});

lineTest("no room is asked for where the prompt shows, nor for an image pasted on its own", function (world, line, clock) {
  world.send([A], "look");
  clock.advance(5000);
  world.screen = TOO_LOW;
  line.pasteImages([B]);
  clock.advance(60000);
  assert.strictEqual(world.roomAsked, 0);
  assert.deepStrictEqual(world.take().slice(-3), [
    ...stopped("b", SENTENCES.tooLowBeforePaste),
    "idle",
  ]);
});

/* The terminal gets too low for the prompt right behind the paste of the line's next image. */
function shrinkBehindPaste(world: World) {
  world.labelAfter = null;
  world.clock.advance(TO_PASTE);
  world.line.interrupted();
  world.show(TOO_LOW);
  world.take();
}

lineTest("a terminal that shrank behind a Send's paste and grew again shows the label", function (world, line, clock) {
  world.send([A], "look");
  shrinkBehindPaste(world);
  clock.advance(9000);
  assert.ok(world.roomAsked > 0);
  line.interrupted();
  world.showLabel();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), ["taken a", "message look", "sent", ...DONE]);
});

lineTest("a terminal that grew only after the stop still finishes the Send", function (world, line, clock) {
  world.send([A], "look");
  shrinkBehindPaste(world);
  clock.advance(10000);
  assert.deepStrictEqual(world.take(), [
    ...stopped("a", SENTENCES.tooLowAfterPaste, SENTENCES.tooLowAfterPasteInSend),
    "not sent",
    "idle",
  ]);
  line.interrupted();
  world.showLabel();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    WAITING,
    "taken a",
    "message look",
    "sent",
    ...DONE,
  ]);
});

lineTest("a terminal that shrank behind the paste of an image on its own, then grew", function (world, line, clock) {
  line.pasteImages([A]);
  shrinkBehindPaste(world);
  clock.advance(10000);
  assert.deepStrictEqual(world.take(), [...stopped("a", SENTENCES.tooLowAfterPaste), "idle"]);
  world.showLabel();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), ["taken a", status(SENTENCES.lateLabel), "idle"]);
});

for (const [name, grows] of [
  ["grows again", true],
  ["stays too low", false],
] as const) {
  lineTest("a terminal that shrinks between a label and the message, and " + name, function (world, line, clock) {
    world.send([A], "look");
    clock.advance(TO_PASTE + 40);
    line.interrupted();
    world.show(TOO_LOW);
    world.take();
    clock.advance(3000);
    assert.ok(world.roomAsked > 0);
    if (grows) world.type("");
    clock.advance(60000);
    assert.deepStrictEqual(
      world.take(),
      grows
        ? ["message look", "sent", ...DONE]
        : [status(ALL_IN_PROMPT.tooLowWithText), "not sent", "idle"],
    );
  });
}

for (const [name, screen, sent, text, sentence] of [
  [
    "a question out of view, with a text",
    QUESTION_OUT_OF_VIEW,
    [A],
    "look",
    ALL_IN_PROMPT.questionWithText,
  ],
  [
    "a question out of view, without a text",
    QUESTION_OUT_OF_VIEW,
    [A],
    "",
    ALL_IN_PROMPT.questionWithoutText,
  ],
  [
    "a question out of view, two images and no text",
    QUESTION_OUT_OF_VIEW,
    [A, B],
    "",
    ALL_IN_PROMPT.twoAndQuestionWithoutText,
  ],
  ["a terminal too low, with a text", TOO_LOW, [A], "look", ALL_IN_PROMPT.tooLowWithText],
  [
    "a terminal too low, two images and a text",
    TOO_LOW,
    [A, B],
    "look",
    ALL_IN_PROMPT.twoAndTooLowWithText,
  ],
  ["a terminal too low, without a text", TOO_LOW, [A], "", ALL_IN_PROMPT.tooLowWithoutText],
] as const) {
  lineTest("all images of a Send are in the prompt before " + name, function (world, line, clock) {
    world.send([...sent], text);
    const lastTaken = "taken " + sent[sent.length - 1].image;
    while (!world.calls.includes(lastTaken)) clock.advance(10);
    line.interrupted();
    world.show(screen);
    world.take();
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), [status(sentence), "not sent", "idle"]);
  });
}

lineTest("a key before the label, and the label shows", function (world, line, clock) {
  world.labelAfter = 3000;
  world.send([A], "look");
  clock.advance(TO_PASTE + 1000);
  line.wrote();
  world.take();
  clock.advance(2000 + 500);
  assert.deepStrictEqual(world.take(), ["taken a", "message look", "sent", ...DONE]);
});

lineTest("a key before the label, and no label", function (world, line, clock) {
  world.labelAfter = null;
  world.send([A], "look");
  clock.advance(TO_PASTE + 1000);
  line.wrote();
  world.take();
  clock.advance(9000);
  assert.deepStrictEqual(world.take(), [
    ...stopped("a", SENTENCES.couldNotCheck, SENTENCES.couldNotCheckInSend),
    "not sent",
    "idle",
  ]);
});

/* Sends A and B with "look" and lets the wait for A's label end without one. */
function missInSend(world: World) {
  world.labelAfter = null;
  world.send([A, B], "look");
  world.clock.advance(TO_PASTE + 10000);
  world.labelAfter = 40;
  world.take();
}

const REST_OF_SEND = [
  status("Uploading image 2 of 2…"),
  "upload b",
  WAITING,
  "paste b",
  "taken b",
  "message look",
  "sent",
  ...DONE,
];

lineTest("a label within a minute of the stop finishes its Send", function (world, line, clock) {
  missInSend(world);
  clock.advance(59999);
  world.showLabel();
  assert.deepStrictEqual(world.take(), [WAITING, "taken a"]);
  assert.strictEqual(line.isSending(), true);
  assert.strictEqual(world.held, true);
  clock.advance(499);
  assert.deepStrictEqual(world.take(), []);
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), REST_OF_SEND);
});

lineTest("a late label finishes a Send that could not be checked", function (world, line, clock) {
  world.labelAfter = null;
  world.send([A, B], "look");
  clock.advance(TO_PASTE + 1000);
  line.wrote();
  world.ready("disconnected");
  line.interrupted();
  clock.advance(60000);
  assert.strictEqual(line.isBusy(), false);
  world.take();
  world.labelAfter = 40;
  world.readiness = "ready";
  world.showLabel();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [WAITING, "taken a", ...REST_OF_SEND]);
});

lineTest("a late label of a Send's second image finishes it", function (world, line, clock) {
  world.send([A, B], "look");
  clock.advance(TO_PASTE + 40 + 500);
  world.labelAfter = null;
  clock.advance(TO_PASTE + 10000);
  world.take();
  world.showLabel();
  clock.advance(500);
  assert.deepStrictEqual(world.take(), [WAITING, "taken b", "message look", "sent", ...DONE]);
});

lineTest("a Send finished by a late label stops when the prompt changes", function (world, line, clock) {
  missInSend(world);
  world.showLabel();
  world.type("", "");
  world.take();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    ...stopped("b", SENTENCES.promptChanged),
    "not sent",
    "idle",
  ]);
});

for (const [name, change] of [
  ["a key since", (world) => world.line.wrote()],
  ["another text in the message box", (world) => (world.messageText = "look here")],
  ["an image removed since", (world) => world.atMessageBox.delete(B.id)],
  ["an image added since", (world) => world.atMessageBox.add(C.id)],
] satisfies [string, (world: World) => unknown][]) {
  lineTest("a late label does not finish its Send after " + name, function (world, line, clock) {
    missInSend(world);
    change(world);
    world.showLabel();
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), ["taken a", status(SENTENCES.lateLabel), "idle"]);
  });
}

for (const [name, change] of [
  ["nothing typed", () => {}],
  ["a key typed", (world) => world.line.wrote()],
  ["a screen that cannot be read", (world) => world.ready("wait")],
] satisfies [string, (world: World) => unknown][]) {
  lineTest("a minute after the stop nothing goes out any more, " + name, function (world, line, clock) {
    missInSend(world);
    change(world);
    clock.advance(59999);
    assert.deepStrictEqual(world.take(), []);
    clock.advance(1);
    assert.deepStrictEqual(world.take(), [status(SENTENCES.stillNotConfirmed)]);
    assert.strictEqual(clock.pending(), 0);
    world.readiness = "ready";
    world.showLabel();
    clock.advance(60000);
    assert.deepStrictEqual(world.take(), []);
  });
}

lineTest("a page that slept past the minute sends nothing", function (world, line, clock) {
  missInSend(world);
  world.screen = promptScreen("[Image #1]");
  clock.sleep(600000);
  assert.deepStrictEqual(world.take(), [status(SENTENCES.stillNotConfirmed)]);
  line.changed();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), []);
});

lineTest("the end of the minute says how many images are in the prompt", function (world, line, clock) {
  world.send([A, B], "look");
  clock.advance(TO_PASTE + 40 + 500);
  world.labelAfter = null;
  clock.advance(TO_PASTE + 10000);
  world.take();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), [
    status(stoppedSendSentence(1, SENTENCES.stillNotConfirmed)),
  ]);
});

lineTest("the minute ends while another image uploads", function (world, line, clock) {
  missInSend(world);
  world.uploads = [];
  line.pasteImages([C]);
  clock.advance(100);
  assert.deepStrictEqual(world.take(), [UPLOADING, "upload c"]);
  clock.advance(60000);
  world.showLabel();
  assert.deepStrictEqual(world.take(), []);
  clock.advance(29999);
  assert.deepStrictEqual(world.take(), []);
  clock.advance(1);
  assert.deepStrictEqual(world.cancelled, ["c"]);
  assert.deepStrictEqual(world.take(), [...stopped("c", SENTENCES.uploadTooSlow), "idle"]);
});

lineTest("the end of the minute leaves a newer notice alone", function (world, line, clock) {
  missInSend(world);
  line.page.status("a newer notice");
  world.take();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), []);
});

lineTest("the minute of an image pasted alone ends without a word", function (world, line, clock) {
  missOne(world);
  clock.advance(60000);
  assert.strictEqual(clock.pending(), 0);
  world.showLabel();
  assert.deepStrictEqual(world.take(), []);
});

lineTest("a label just within the 60 seconds after the stop, after a key", function (world, line, clock) {
  missInSend(world);
  line.wrote();
  clock.advance(59999);
  world.showLabel();
  assert.deepStrictEqual(world.take(), ["taken a", status(SENTENCES.lateLabel)]);
});

lineTest("a late label after a drop is not looked for", function (world, line, clock) {
  missInSend(world);
  line.drop();
  world.showLabel();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), []);
});

lineTest("an upload has 90 seconds", function (world, line, clock) {
  world.uploads = [];
  world.send([A, B], "look");
  clock.advance(100);
  world.take();
  clock.advance(89999);
  assert.deepStrictEqual(world.take(), []);
  assert.deepStrictEqual(world.cancelled, []);
  clock.advance(1);
  assert.deepStrictEqual(world.cancelled, ["a"]);
  assert.deepStrictEqual(world.take(), [
    ...stopped("a b", SENTENCES.uploadTooSlow),
    "not sent",
    "idle",
  ]);
  world.uploads.shift()!();
  clock.advance(60000);
  assert.deepStrictEqual(world.take(), []);
});

lineTest("the upload of a Send's second image takes too long", function (world, line, clock) {
  reachWrite(world, BEFORE_A_WRITE["during the second image's upload"]);
  clock.advance(90000);
  assert.deepStrictEqual(world.cancelled, ["b"]);
  assert.deepStrictEqual(world.take(), [
    ...stopped("b", SENTENCES.uploadTooSlow, stoppedSendSentence(1, SENTENCES.uploadTooSlow)),
    "not sent",
    "idle",
  ]);
});

lineTest("an upload that was answered is not cancelled", function (world, line, clock) {
  world.send([A, B], "look");
  clock.advance(60000);
  world.refusals.c = REFUSAL;
  world.send([C], "look");
  clock.advance(60000);
  assert.deepStrictEqual(world.cancelled, []);
});

lineTest("a page whose uploads cannot be cancelled", function (world, line, clock) {
  line.page.upload = () => {};
  line.pasteImages([A]);
  clock.advance(100 + 90000);
  assert.deepStrictEqual(world.take(), [
    UPLOADING,
    ...stopped("a", SENTENCES.uploadTooSlow),
    "idle",
  ]);
});

/* Two pending images, of which the board could not check the first. */
function uncheckedImages() {
  const pending = new PendingImages<string>();
  pending.add(["a", "b"]);
  pending.keep(pending.list(), SENTENCES.couldNotCheck);
  return pending;
}

test("an image that may be in the prompt already is warned of once", function () {
  const pending = uncheckedImages();
  assert.deepStrictEqual(
    pending.list().map((entry) => entry.mayBeInPrompt),
    [true, false],
  );
  assert.strictEqual(pending.warnBeforeSend(), true);
  assert.strictEqual(pending.warnBeforeSend(), false);
  assert.strictEqual(pending.list()[0].state, "failed");
});

test("images kept for another reason are not warned of", function () {
  const pending = new PendingImages<string>();
  pending.add(["a"]);
  assert.strictEqual(pending.warnBeforeSend(), false);
  pending.keep(pending.list(), SENTENCES.uploadTooSlow);
  assert.strictEqual(pending.warnBeforeSend(), false);
});

for (const reason of [
  SENTENCES.noLabel,
  SENTENCES.questionAfterPaste,
  SENTENCES.tooLowAfterPaste,
]) {
  test("an image is not confirmed and warned of: " + reason, function () {
    const pending = new PendingImages<string>();
    pending.add(["a"]);
    pending.keep(pending.list(), reason);
    assert.strictEqual(isUnconfirmed(pending.list()[0].reason), true);
    assert.strictEqual(pending.list()[0].mayBeInPrompt, true);
    assert.strictEqual(pending.warnBeforeSend(), true);
  });
}

test("images put back are still warned of", function () {
  const pending = uncheckedImages();
  const list = pending.list();
  pending.clear();
  assert.strictEqual(pending.warnBeforeSend(), false);
  pending.putBack(list);
  assert.strictEqual(pending.warnBeforeSend(), true);
});

test("an image removed or sent again is not warned of", function () {
  const removed = uncheckedImages();
  removed.remove(removed.list()[0].id);
  assert.strictEqual(removed.warnBeforeSend(), false);
  const sent = uncheckedImages();
  sent.sending(sent.list()[0].id);
  assert.strictEqual(sent.warnBeforeSend(), false);
});

const ROOM: Size = { cols: 100, rows: 30 };
const OTHER_ROOM: Size = { cols: 120, rows: 40 };

/* The world's readiness as the terminal's size decides it: an active page that owns the size.
   `told` is a fact that answers all the page has asked, with the terminal at its size. */
function sizeDecides(world: World) {
  const terminal = { room: ROOM, size: ROOM };
  let generation = 0;
  const follower = new Follower(
    {
      measure: () => terminal.room,
      current: () => terminal.size,
      send: () => true,
      mayHaveSettled: () => world.line.changed(),
    },
    {
      visible: true,
      focused: true,
      setTimeout: world.clock.setTimeout,
      clearTimeout: world.clock.clearTimeout,
    },
  );
  Object.defineProperty(world, "readiness", {
    get: (): Readiness => (follower.isSettled() ? "ready" : "wait"),
  });
  function told(owner: SizeFact["owner"], size: Size, outcome: SizeFact["outcome"] = "applied") {
    terminal.size = size;
    generation += 1;
    follower.factApplied({ generation, owner, ...size, answered: follower.seq, outcome });
  }
  follower.connected();
  follower.resetApplied();
  told("you", ROOM);
  follower.responderApplied(true);
  world.clock.advance(250);
  told("you", ROOM);
  return {
    told: told,
    changeRoom: function (room: Size) {
      terminal.room = room;
      follower.roomChanged();
      world.clock.advance(250);
    },
  };
}

type DecidingSize = ReturnType<typeof sizeDecides>;

for (const [name, change] of [
  ["another page's room changes", (size) => size.told("page", OTHER_ROOM)],
  [
    "its page's request for a new room is under way",
    function (size, clock) {
      size.changeRoom(OTHER_ROOM);
      clock.advance(2000);
      size.told("you", OTHER_ROOM);
    },
  ],
  [
    "its page's request is refused",
    function (size, clock) {
      size.changeRoom(OTHER_ROOM);
      clock.advance(2000);
      size.told("page", ROOM, "refused");
    },
  ],
  [
    "its page's request is answered with not yet and nothing after it",
    function (size, clock) {
      size.changeRoom(OTHER_ROOM);
      clock.advance(3000);
      size.told("you", OTHER_ROOM, "notYet");
    },
  ],
] satisfies [string, (size: DecidingSize, clock: TestClock) => void][]) {
  lineTest("a Send goes through while " + name, function (world, line, clock) {
    const size = sizeDecides(world);
    world.send([A], "look");
    clock.advance(TO_PASTE);
    change(size, clock);
    clock.advance(20000);
    assert.deepStrictEqual(world.take().slice(-5), [
      "taken a",
      "message look",
      "sent",
      ...DONE,
    ]);
  });
}

lineTest("a Send whose page is never answered about its size ends with the image unchecked", function (world, line, clock) {
  const size = sizeDecides(world);
  world.send([A], "look");
  clock.advance(TO_PASTE);
  size.changeRoom(OTHER_ROOM);
  clock.advance(60000);
  assert.ok(world.take().includes(status(SENTENCES.couldNotCheckInSend)));
});
