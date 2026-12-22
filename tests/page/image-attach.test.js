"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const { Terminal } = require(
  path.join(__dirname, "..", "..", "vendor", "xterm", "xterm.js"),
);
const {
  readPrompt,
  labelShown,
  labelHolds,
  SENTENCES,
  sendingSentence,
  stoppedSendSentence,
  handedOver,
  destination,
  imageType,
  sendForm,
  drawnSize,
  PendingImages,
  PasteKey,
} = require(path.join(__dirname, "..", "..", "image-attach.js"));
const screens = require(
  path.join(__dirname, "fixtures", "prompt-screens.json"),
);

/* The emulator's buffer showing `screen`, whose characters are all one cell wide. */
function bufferOf(screen) {
  return {
    baseY: 0,
    cursorX: screen.cursor[0],
    cursorY: screen.cursor[1],
    getLine: function (y) {
      if (y < 0 || y >= screen.rows.length) return undefined;
      const text = screen.rows[y].padEnd(screen.cols);
      return {
        translateToString: function (trimRight, start, end) {
          const part = text.slice(start, end);
          return trimRight ? part.trimEnd() : part;
        },
        getCell: function (x) {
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

function read(screen) {
  return readPrompt(bufferOf(screen));
}

/* The reading of a real emulator that was given `data`. */
async function readTerminal(data, options) {
  const term = new Terminal({ allowProposedApi: true, cols: 40, rows: 5, ...options });
  await new Promise(function (resolve) {
    term.write(data, resolve);
  });
  return readPrompt(term.buffer.active);
}

test("the fixtures hold every case", function () {
  assert.strictEqual(screens.label.length, 26);
  assert.strictEqual(screens.secondLook.length, 6);
});

for (const screen of screens.label) {
  test("label: " + screen.name, function () {
    const before = read(screen.before);
    assert.strictEqual(!before.blank, screen.expect.prompt);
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
    blank: true,
    plain: false,
    underEcho: false,
  });
});

test("an empty buffer holds no prompt", function () {
  const reading = read({ cols: 80, cursor: [2, 1], rows: [], shaded: [] });
  assert.deepStrictEqual(reading, {
    text: "",
    blank: true,
    plain: false,
    underEcho: false,
  });
});

test("wide characters before the cursor are read up to the cursor and no further", async function () {
  const before = await readTerminal("❯ 日本");
  assert.deepStrictEqual(before, {
    text: "❯日本",
    blank: false,
    plain: true,
    underEcho: false,
  });

  const now = await readTerminal("❯ 日本 [Image #1]");
  assert.strictEqual(now.text, "❯日本[Image#1]");
  assert.strictEqual(labelShown(before, now), true);

  const behind = await readTerminal("❯ 日本 [Image #1] and\x1b[4D");
  assert.strictEqual(behind.text, "❯日本[Image#1]");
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

function from(source, state) {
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

function bytesOf(head, length) {
  const bytes = new Uint8Array(length || head.length);
  bytes.set(Array.from(head, (character) => character.charCodeAt(0)));
  return bytes;
}

const LIMITS = {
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
  const onlyPng = { maxBytes: LIMITS.maxBytes, types: ["image/png"] };
  assert.strictEqual(sendForm(bytesOf(HEADS["image/gif"]), onlyPng), "smaller");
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

function images(pending) {
  return pending.list().map((entry) => entry.image);
}

function numbered(count) {
  return Array.from({ length: count }, (_, index) => "image " + (index + 1));
}

test("pending images are added in order, each waiting and with an id of its own", function () {
  const pending = new PendingImages();
  assert.deepStrictEqual(pending.add(["a", "b"]), []);
  pending.add(["c"]);
  assert.deepStrictEqual(images(pending), ["a", "b", "c"]);
  assert.strictEqual(new Set(pending.list().map((entry) => entry.id)).size, 3);
  assert.ok(pending.list().every((entry) => entry.state === "waiting" && !entry.reason));
});

test("what does not fit among 10 pending images is given back", function () {
  const pending = new PendingImages();
  pending.add(numbered(8));
  assert.deepStrictEqual(pending.add(["i", "j", "k", "l"]), ["k", "l"]);
  assert.strictEqual(pending.list().length, 10);
  assert.deepStrictEqual(pending.add(["m"]), ["m"]);
});

test("a pending image is removed by its id, once", function () {
  const pending = new PendingImages();
  pending.add(["a", "b"]);
  const [first] = pending.list();
  assert.strictEqual(pending.remove(first.id).image, "a");
  assert.strictEqual(pending.remove(first.id), null);
  assert.deepStrictEqual(images(pending), ["b"]);
});

test("clearing gives back every pending image", function () {
  const pending = new PendingImages();
  pending.add(["a", "b"]);
  assert.deepStrictEqual(
    pending.clear().map((entry) => entry.image),
    ["a", "b"],
  );
  assert.deepStrictEqual(pending.list(), []);
});

test("an image on its way is marked as being sent", function () {
  const pending = new PendingImages();
  pending.add(["a"]);
  const [entry] = pending.list();
  pending.sending(entry.id);
  assert.strictEqual(pending.list()[0].state, "sending");
  pending.sending(entry.id + 1);
});

test("changing the list given out changes nothing pending", function () {
  const pending = new PendingImages();
  pending.add(["a"]);
  pending.list()[0].state = "failed";
  assert.strictEqual(pending.list()[0].state, "waiting");
});

test("images not taken stay where they are, the first one failed with the reason", function () {
  const pending = new PendingImages();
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

test("an image not taken is accepted as the eleventh", function () {
  const pending = new PendingImages();
  const straight = pending.enter("straight");
  pending.add(numbered(10));
  pending.keep([straight], "no label");
  assert.strictEqual(pending.list().length, 11);
});

test("images not taken stand before those added later, in the order given", function () {
  const pending = new PendingImages();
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
  const keys = [];
  const key = new PasteKey(() => keys.push("given back"), clock);
  return { clock: clock, keys: keys, key: key };
}

/* A clock the test moves by hand; a timer runs when the clock reaches its due time. */
function newClock() {
  let now = 0;
  let lastId = 0;
  const timers = new Map();
  return {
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
      now += ms;
      for (const [id, timer] of [...timers]) {
        if (timer.due > now) continue;
        timers.delete(id);
        timer.callback();
      }
    },
  };
}

for (const kind of ["text", "images"]) {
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

test("a key handled while it is given back gives nothing more back", function () {
  const clock = newClock();
  let given = 0;
  const key = new PasteKey(function () {
    given += 1;
    key.otherKey();
  }, clock);
  key.press();
  key.otherKey();
  assert.strictEqual(given, 1);
});

test("the sentences are the ones shown", function () {
  assert.deepStrictEqual(SENTENCES, {
    sending: "Sending image…",
    noPrompt:
      "The session shows no prompt that can take an image. It may be showing a menu or its transcript. Nothing was sent; your message and images are kept.",
    noLabelInSend:
      "The session did not take the image. It may be showing a question, a menu or its transcript. Nothing was sent; your message and images are kept. If the image's path shows in the prompt as text, delete it there. If the terminal shows [Image #N] for it after all, remove the image here before you send again.",
    noLabel:
      "The session did not take the image. It may be showing a question, a menu or its transcript. The image is kept at the message box. If its path shows in the prompt as text, delete it there. If the terminal shows [Image #N] for it after all, remove the image here.",
    promptChanged:
      "The image's label showed, then the prompt changed. Nothing more was sent; look at the terminal.",
    lateLabel: "The session took the image after all. It is in the prompt.",
    noPaste: "the session's program takes no paste at the moment",
    notRegistered: "a session that has not registered yet takes no images",
    tooMany: "at most 10 images can wait at the message box",
    unreadable: "this browser cannot read the image",
    tooLarge: "the image is larger than 5 MiB, even when made smaller",
  });
  assert.strictEqual(sendingSentence(2, 3), "Sending image 2 of 3…");
});

test("a Send stopped after some images says how many are in the prompt", function () {
  assert.strictEqual(
    stoppedSendSentence(2),
    "The message was not sent. 2 images are already in the session's prompt; the others are kept here. The session did not take the next one: it may be showing a question, a menu or its transcript.",
  );
  assert.strictEqual(
    stoppedSendSentence(1, "the session does not answer"),
    "The message was not sent. 1 image is already in the session's prompt; the others are kept here. the session does not answer",
  );
});
