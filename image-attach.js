/* The page's rules for an image given to a session: what a paste or a drop holds, where an image
   goes, in what form, in what order images are made ready, which wait at the message box, what
   becomes of a Ctrl+V, and the line in which images and a Send go into the prompt.

   Claude Code attaches an image whose path is pasted into its prompt and shows an image label,
   `[Image #N]`, for it. Whether it did can only be read from the terminal emulator's screen, and
   only while everything received has been parsed. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.ImageAttach = factory();
})(this, function () {
  "use strict";

  /* A label as it ends the prompt text, which holds no blanks. */
  var LABEL_AT_END = /\[Image#\d+\]$/;
  /* The mark of the lines Claude Code prints under the echo of a sent prompt. */
  var UNDER_ECHO = /^\s*⎿/;
  /* A row of the agent list, the main session and a subagent below the prompt. The mark is filled
     for the one whose view is open. */
  var AGENT_ROW = /^[❯\s]\s[●◯]\s\S/;
  var MAIN_ROW = /^[❯\s]\s([●◯])\smain\s*$/;
  /* What the empty prompt of a subagent's view shows, without blanks. */
  var AGENT_PLACEHOLDER = /^❯Message@[^…]+…$/;

  var MAX_EDGE = 2000;
  var MAX_PENDING = 10;
  /* How long a Ctrl+V waits for the browser's paste before the key goes to the session. */
  var PASTE_KEY_WAIT_MS = 250;
  /* How long after that a paste still counts as the given-back key's own. */
  var LATE_PASTE_MS = 1000;
  /* The keyCode of V, which is the same with Caps Lock and in a layout of another script. */
  var V_KEY = 86;
  /* How long a pasted path waits for its label, and how long the line waits for a terminal that can
     be read. */
  var LABEL_WAIT_MS = 10000;
  var READY_WAIT_MS = 10000;
  /* From a label to the page's next write. A message or Enter sooner after it may lose the image. */
  var AFTER_LABEL_MS = 500;
  /* Between two readings of the prompt that must agree, and before a failed second look is repeated:
     a redraw passes through half-drawn moments. */
  var READING_GAP_MS = 100;
  /* How long the line looks for the prompt before the page says so. */
  var SAY_LOOKING_MS = 1000;

  /* What the emulator sends by itself: its answers to the program's queries (CSI, and DCS and OSC
     with their end) and its focus reports. With a modifier, F3 has the form of a cursor position in
     the first row, and counts as the key. */
  var REPORT =
    /^\x1b(?:\[(?:[IO]|(?!1;[2-8]R)[?>=]?[\d;]*\$?[cnyRt]|\?\d+u)|[P\]][^]*(?:\x07|\x1b\\))$/;

  var SENTENCES = {
    sending: "Sending image\u2026",
    looking: "Looking for the session's prompt\u2026",
    noPrompt:
      "The session shows no prompt that can take an image: a menu, a question or its transcript " +
      "is in front of it, or the prompt's last line is empty. Close what is open in the " +
      "terminal, then send again. Nothing was sent; your message and images are kept.",
    unsteady:
      "The session's screen kept changing for 10 seconds, so the board could not find its " +
      "prompt. Send again when it is calm. Nothing was sent; your message and images are kept.",
    notConnected:
      "The terminal is not connected to the session. Send again when it shows the session. " +
      "Nothing was sent; your message and images are kept.",
    noLabelInSend:
      "The session did not take the image. It may be showing a question, a menu or its " +
      "transcript. Nothing was sent; your message and images are kept. If the image's path shows " +
      "in the prompt as text, delete it there. If the terminal shows [Image #N] for it after " +
      "all, remove the image here before you send again.",
    noLabel:
      "The session did not take the image. It may be showing a question, a menu or its " +
      "transcript. The image is kept at the message box. If its path shows in the prompt as " +
      "text, delete it there. If the terminal shows [Image #N] for it after all, remove the " +
      "image here.",
    promptChanged:
      "The image's label showed, then the prompt changed. Nothing more was sent; look at the " +
      "terminal.",
    inAgentList:
      "The images are in the prompt, but the cursor is in the list of agents below it, where " +
      "Enter would not send them. Press Escape in the terminal, then Enter.",
    toSubagent:
      "The image went to the subagent whose view is open. It gets the file's path, not the " +
      "picture, and must read the file itself.",
    lateLabel: "The session took the image after all. It is in the prompt.",
    noPaste: "the session's program takes no paste at the moment",
    notRegistered: "a session that has not registered yet takes no images",
    tooMany: "at most " + MAX_PENDING + " images can wait at the message box",
    unreadable: "this browser cannot read the image",
    tooLarge: "the image is larger than 5 MiB, even when made smaller",
  };

  /* The status of a Send while it puts its image `position` of `total` into the prompt. */
  function sendingSentence(position, total) {
    return "Sending image " + position + " of " + total + "\u2026";
  }

  /* Why a Send stopped after `taken` of its images were in the prompt: `refusal` is the server's
     sentence, or nothing when the session did not take the next image. */
  function stoppedSendSentence(taken, refusal) {
    var there = taken === 1 ? "1 image is" : taken + " images are";
    return (
      "The message was not sent. " +
      there +
      " already in the session's prompt; the others are kept here. " +
      (refusal ||
        "The session did not take the next one: it may be showing a question, a menu or its " +
          "transcript.")
    );
  }

  /* What a paste, or with `dropped` a drop, holds. `handed` is `{text, files: [{type}]}`. A paste
     with plain text is text whatever else it holds; a dragged picture may carry its address as
     text, so of a drop only the files count. */
  function handedOver(handed, dropped) {
    if (!dropped && handed.text) return { kind: "text", images: [] };
    var images = handed.files.filter(function (file) {
      return file.type.startsWith("image/");
    });
    return { kind: images.length ? "images" : "nothing", images: images };
  }

  /* Where an image goes: straight into the "prompt" or to the "pending" images at the message box.
     `from` is "terminal", "message-box" or "button"; `pending` counts the pending images. */
  function destination(input) {
    if (input.from === "terminal") return "prompt";
    if (input.from === "message-box") return "pending";
    var composing = input.messageFocused || input.messageText !== "" || input.pending > 0;
    return composing ? "pending" : "prompt";
  }

  function holds(bytes, at, signature) {
    for (var i = 0; i < signature.length; i++) {
      if (bytes[at + i] !== signature.charCodeAt(i)) return false;
    }
    return true;
  }

  /* The type the first bytes of an image say it has, or null. */
  function imageType(bytes) {
    if (holds(bytes, 0, "\x89PNG\r\n\x1a\n")) return "image/png";
    if (holds(bytes, 0, "\xff\xd8\xff")) return "image/jpeg";
    if (holds(bytes, 0, "GIF87a") || holds(bytes, 0, "GIF89a")) return "image/gif";
    if (holds(bytes, 0, "RIFF") && holds(bytes, 8, "WEBP")) return "image/webp";
    return null;
  }

  /* Whether the server takes an image of `size` bytes. `limits` is `{maxBytes, types}`. */
  function fits(size, limits) {
    return size <= limits.maxBytes;
  }

  /* Whether the image of these bytes is sent "asIs" or has to be made "smaller", which also turns
     a type the server does not take into one it does. */
  function sendForm(bytes, limits) {
    var taken = limits.types.indexOf(imageType(bytes)) >= 0 && fits(bytes.length, limits);
    return taken ? "asIs" : "smaller";
  }

  /* The size at which an image of `width` by `height` is drawn to make it smaller. */
  function drawnSize(width, height) {
    var scale = Math.min(1, MAX_EDGE / Math.max(width, height));
    return {
      width: Math.max(1, Math.round(width * scale)),
      height: Math.max(1, Math.round(height * scale)),
    };
  }

  /* The images given to the page that are not ready yet. They are made ready one at a time, because
     a decoded image is large, and handed on gesture by gesture in the order given, however long one
     takes. `prepare(image, done)` calls `done(refusal, ready)` with one of the two. */
  function ImageIntake(prepare) {
    this.prepare = prepare;
    this.gestures = [];
  }

  /* Takes the images of one paste, drop or choice of files, and calls `deliver(ready, refusals)`
     once each of them is ready or refused. */
  ImageIntake.prototype.give = function (images, deliver) {
    this.gestures.push({ images: images.slice(), ready: [], refusals: [], deliver: deliver });
    if (this.gestures.length === 1) this.prepareNext();
  };

  /* Whether images are being made ready. A message sent now would overtake them. */
  ImageIntake.prototype.isBusy = function () {
    return this.gestures.length > 0;
  };

  /* Another session is shown: nothing given so far is delivered. */
  ImageIntake.prototype.drop = function () {
    this.gestures = [];
  };

  ImageIntake.prototype.prepareNext = function () {
    var self = this;
    var gesture = this.gestures[0];
    if (!gesture) return;
    if (!gesture.images.length) {
      this.gestures.shift();
      gesture.deliver(gesture.ready, gesture.refusals);
      this.prepareNext();
      return;
    }
    this.prepare(gesture.images.shift(), function (refusal, ready) {
      if (self.gestures[0] !== gesture) return;
      if (refusal) gesture.refusals.push(refusal);
      else gesture.ready.push(ready);
      self.prepareNext();
    });
  };

  /* The pending images of one session, in the order they were given to the page. Each is an entry
     `{id, image, state, reason}`: `image` is the page's own value, `state` "waiting", "sending" or
     "failed", and `reason` says why it failed. */
  function PendingImages() {
    this.entries = [];
    this.lastId = 0;
  }

  /* An entry for `image` that is not among the pending ones. It fixes the image's place in the
     order for an image that goes straight into the prompt and may still have to be kept. */
  PendingImages.prototype.enter = function (image) {
    this.lastId += 1;
    return { id: this.lastId, image: image, state: "waiting", reason: null };
  };

  /* Adds what fits and returns the images that did not. */
  PendingImages.prototype.add = function (images) {
    var fitting = Math.max(0, MAX_PENDING - this.entries.length);
    images.slice(0, fitting).forEach(function (image) {
      this.entries.push(this.enter(image));
    }, this);
    return images.slice(fitting);
  };

  /* Keeps the entries whose images the session did not take, however many are pending: the first
     as failed with `reason`, if there is one, the others as waiting. */
  PendingImages.prototype.keep = function (kept, reason) {
    kept.forEach(function (entry, position) {
      var held = this.find(entry.id);
      if (!held) {
        held = { id: entry.id, image: entry.image };
        this.entries.push(held);
      }
      var failed = position === 0 && !!reason;
      held.state = failed ? "failed" : "waiting";
      held.reason = failed ? reason : null;
    }, this);
    this.entries.sort(function (a, b) {
      return a.id - b.id;
    });
  };

  PendingImages.prototype.sending = function (id) {
    var entry = this.find(id);
    if (!entry) return;
    entry.state = "sending";
    entry.reason = null;
  };

  /* The entry removed, or null when `id` is not pending. */
  PendingImages.prototype.remove = function (id) {
    var entry = this.find(id);
    if (!entry) return null;
    this.entries.splice(this.entries.indexOf(entry), 1);
    return entry;
  };

  /* The entries removed. */
  PendingImages.prototype.clear = function () {
    return this.entries.splice(0);
  };

  PendingImages.prototype.list = function () {
    return this.entries.map(function (entry) {
      return { id: entry.id, image: entry.image, state: entry.state, reason: entry.reason };
    });
  };

  PendingImages.prototype.find = function (id) {
    return (
      this.entries.find(function (entry) {
        return entry.id === id;
      }) || null
    );
  };

  /* What becomes of a Ctrl+V that the page turns into the browser's paste. Each press ends in one
     way: the paste holds text or images, or `giveBack()` passes the key on to the session. */
  function PasteKey(giveBack, options) {
    options = options || {};
    this.giveBack = giveBack;
    this.setTimer =
      options.setTimeout ||
      function (callback, ms) {
        return setTimeout(callback, ms);
      };
    this.clearTimer =
      options.clearTimeout ||
      function (timer) {
        clearTimeout(timer);
      };
    this.waitTimer = null;
    /* Pending while the paste of a key already given back may still arrive. */
    this.lateTimer = null;
    this.givingBack = false;
    /* Whether the emulator was kept from a press whose release is still to come. */
    this.withheld = false;
  }

  /* Takes every key event of the terminal and answers whether the emulator must not see it: a Ctrl+V
     as a whole, or the program could get a release without its press. The key given back passes. */
  PasteKey.prototype.withholds = function (event) {
    if (this.givingBack) return false;
    if (event.type === "keydown") {
      var pastes =
        event.keyCode === V_KEY &&
        event.ctrlKey &&
        !event.shiftKey &&
        !event.altKey &&
        !event.metaKey;
      if (pastes) this.press();
      else this.otherKey();
      if (event.keyCode === V_KEY) this.withheld = pastes;
      return pastes;
    }
    if (event.type === "keypress") return this.withheld && event.ctrlKey;
    if (!this.withheld || event.keyCode !== V_KEY) return false;
    this.withheld = false;
    return true;
  };

  PasteKey.prototype.press = function () {
    this.otherKey();
    var self = this;
    this.waitTimer = this.setTimer(function () {
      self.waitTimer = null;
      self.giveUpWaiting();
    }, PASTE_KEY_WAIT_MS);
  };

  /* Called before any other key is let through, so that the session gets the keys in order. */
  PasteKey.prototype.otherKey = function () {
    if (this.waitTimer === null) return;
    this.cancel();
    this.giveUpWaiting();
  };

  /* Takes the kind handedOver() gave for a `paste` event and answers what the page does with the
     event: handle its "text" or "images", "ignore" it (stop it), or "leave" it alone. */
  PasteKey.prototype.pasted = function (kind) {
    if (this.waitTimer !== null) {
      this.cancel();
      if (kind !== "nothing") return kind;
      this.returnKey();
      return "ignore";
    }
    if (this.lateTimer !== null) {
      this.forgetLatePaste();
      return "ignore";
    }
    return kind === "nothing" ? "leave" : kind;
  };

  /* Ends a wait without giving the key back, for a terminal that closes or loses the focus. */
  PasteKey.prototype.cancel = function () {
    if (this.waitTimer === null) return;
    this.clearTimer(this.waitTimer);
    this.waitTimer = null;
  };

  PasteKey.prototype.giveUpWaiting = function () {
    var self = this;
    this.forgetLatePaste();
    this.lateTimer = this.setTimer(function () {
      self.lateTimer = null;
    }, LATE_PASTE_MS);
    this.returnKey();
  };

  PasteKey.prototype.returnKey = function () {
    this.givingBack = true;
    try {
      this.giveBack();
    } finally {
      this.givingBack = false;
    }
  };

  PasteKey.prototype.forgetLatePaste = function () {
    if (this.lateTimer === null) return;
    this.clearTimer(this.lateTimer);
    this.lateTimer = null;
  };

  /* The whole row `y`, or up to the cell `end`. The cut is left to the emulator because a wide
     character is one character in two cells. */
  function rowText(buffer, y, end) {
    var line = buffer.getLine(y);
    return line ? line.translateToString(false, 0, end) : "";
  }

  function startsWithText(row) {
    return /^\S/.test(row);
  }

  /* The agent list at the end of the screen with the prompt box above it, or null. Only the shape
     measured on real Claude Code is known, a list of `main` and one subagent; any other is null.
     `focused` is the list's row with the focus, or -1; `first` and `last` are the prompt's rows;
     `inView` says that a subagent's view is open. */
  function findAgentList(buffer) {
    var top = buffer.baseY;
    var end = buffer.length - 1;
    while (end >= top && !rowText(buffer, end).trim()) end--;

    var main = end - 1;
    var last = main - 4;
    if (last <= top) return null;

    var mainRow = MAIN_ROW.exec(rowText(buffer, main));
    if (!mainRow || !AGENT_ROW.test(rowText(buffer, end))) return null;
    var focused = [main, end].filter(function (y) {
      return rowText(buffer, y).charAt(0) === "❯";
    });
    if (focused.length > 1) return null;

    if (rowText(buffer, main - 1).trim()) return null;
    if (!/^\s\s\S/.test(rowText(buffer, main - 2))) return null;
    if (!/^─{3,}\s*$/.test(rowText(buffer, main - 3))) return null;

    var first = last;
    while (first > top && !startsWithText(rowText(buffer, first))) first--;
    if (first === top || rowText(buffer, first).charAt(0) !== "❯") return null;
    if (rowText(buffer, first - 1).charAt(0) !== "─") return null;

    return {
      focused: focused.length ? focused[0] : -1,
      first: first,
      last: last,
      inView: mainRow[1] === "◯",
    };
  }

  /* The prompt while the agent list below it has the focus. Claude Code still puts a paste into the
     prompt then, but the cursor stands in the list, so the whole prompt box is read. */
  function readPromptAboveList(buffer, list) {
    var text = "";
    var underEcho = false;
    for (var y = list.first; y <= list.last; y++) {
      var row = rowText(buffer, y);
      if (UNDER_ECHO.test(row)) underEcho = true;
      text += row;
    }
    text = text.replace(/\s/g, "");
    return {
      text: AGENT_PLACEHOLDER.test(text) ? "❯" : text,
      blank: false,
      plain: !!buffer.getLine(list.first).getCell(0).isBgDefault(),
      underEcho: underEcho,
      inList: true,
      inView: list.inView,
    };
  }

  /* What the emulator's active `buffer` shows of the prompt the cursor is in, or of the one above the
     agent list when that has the focus. `text` is the prompt text: the rows from the prompt's first,
     the nearest at or above the cursor's that does not start with a blank, down to the cursor, or the
     whole prompt above a focused list, without any blanks, because a narrow terminal breaks a label
     at its own space. `blank`: nothing stands left of the cursor in its row, so this is no prompt
     that can take an image. `plain`: the cell left of the cursor, or the prompt's mark above a
     focused list, has the default background, which the echo of a sent prompt has not. `underEcho`:
     one of the rows is a line under such an echo. `inList`: the agent list has the focus. `inView`: a
     subagent's view is open. The last two are for what the page says; no comparison of readings uses
     them, because the focus may move between two readings. */
  function readPrompt(buffer) {
    var cursorRow = buffer.baseY + buffer.cursorY;
    var list = findAgentList(buffer);
    if (list && list.focused === cursorRow && buffer.cursorX === 0) {
      return readPromptAboveList(buffer, list);
    }

    var first = cursorRow;
    while (first > 0 && !startsWithText(rowText(buffer, first))) first--;

    var text = "";
    var underEcho = false;
    for (var y = first; y <= cursorRow; y++) {
      var row = rowText(buffer, y);
      if (UNDER_ECHO.test(row)) underEcho = true;
      text += y < cursorRow ? row : rowText(buffer, y, buffer.cursorX);
    }

    var line = buffer.getLine(cursorRow);
    var left = line && buffer.cursorX > 0 ? line.getCell(buffer.cursorX - 1) : null;
    return {
      text: text.replace(/\s/g, ""),
      blank: !rowText(buffer, cursorRow, buffer.cursorX).trim(),
      plain: !!left && !!left.isBgDefault(),
      underEcho: underEcho,
      inList: false,
      inView: !!list && list.inView,
    };
  }

  /* Whether a new label stands at the cursor in the reading `now` that was not there in `before`.
     The label's number says nothing: it goes on after `/clear`, and it jumps. */
  function labelShown(before, now) {
    if (before.blank || now.blank) return false;
    if (!now.plain || now.underEcho) return false;
    return (
      now.text.length > before.text.length &&
      now.text.startsWith(before.text) &&
      LABEL_AT_END.test(now.text)
    );
  }

  /* The second look: whether the prompt of the reading `now` still holds what it held in `shown`,
     the reading in which the label had shown. Text typed behind the label does no harm. */
  function labelHolds(shown, now) {
    return now.text.startsWith(shown.text);
  }

  function sameReading(a, b) {
    return (
      a.text === b.text &&
      a.blank === b.blank &&
      a.plain === b.plain &&
      a.underEcho === b.underEcho
    );
  }

  /* Whether `data`, which the emulator hands over for the session, is its own report and not the
     user's input. A report changes nothing in the prompt. */
  function isReport(data) {
    return REPORT.test(data);
  }

  /* The line in which everything the page itself writes into one terminal's prompt goes: images, each
     only after the label of the one before, and a Send behind its images. When an image is not taken
     the whole line stops, so a message never goes without its images.

     An image is the page's own value with an `id`. `clock` is `{now, setTimeout, clearTimeout}`.
     `page` has:
     - `readiness()`: "disconnected" while the terminal is not connected, "wait" while output is
       not parsed or a size is under way, "noPaste" when bracketed paste is off, or "ready";
     - `read()`: the reading of readPrompt(); called only for "ready" and "noPaste", because the
       screen cannot be read otherwise;
     - `upload(image, done)`, which calls `done(refusal, path)` with one of the two;
     - `paste(path)`, `sendMessage(text)` and `pressEnter()`;
     - `hold()`: nothing else is to be written into the prompt from now on; called again for each
       further step and after an interruption, which renews it. `release()`: the line that held
       has ended, once for all its calls of `hold()`;
     - `taken(image)`: its label has shown; answers whether the image was at the message box;
     - `kept(images, reason)`: these are pending images now, the first failed with the reason;
     - `status(sentence, underWay)`, or null when there is nothing more to say; `underWay` when the
       sentence is about work that goes on;
     - `ended(sent)`: the Send is over;
     - `idle()`: the line has ended. */
  function ImageLine(page, clock) {
    this.page = page;
    this.clock = clock;
    /* What is still to be done, in order: `{image, send}`, where `send` is null for an image pasted
       straight into the prompt, and `{send}` for the message or Enter that ends a Send. */
    this.steps = [];
    /* What the line waits for, a new object at each change, or null when it is idle. At its `due`
       time the line looks by itself. */
    this.phase = null;
    this.timer = null;
    /* The sentence about work under way that the page shows, or null. */
    this.progress = null;
    /* Whether the line has pasted an image since it was last idle. */
    this.pasted = false;
    /* Whether an image of the line went into the prompt of a subagent's view. */
    this.toSubagent = false;
    /* Whether the line holds the prompt, from before it reads it for a path to paste until it
       ends. */
    this.holding = false;
    /* The last image whose wait ended without a label, until the page's next write:
       `{image, before, searching}`. */
    this.missed = null;
    /* Until when the line writes nothing because an interruption cut short the wait for a label or
       the pause after it. */
    this.heldUntil = 0;
  }

  ImageLine.prototype.pasteImages = function (images) {
    this.append(
      images.map(function (image) {
        return { image: image, send: null };
      }),
    );
  };

  /* Without text the images are sent with Enter. Does nothing while another Send is in the line. */
  ImageLine.prototype.send = function (images, text) {
    if (this.isSending() || (!images.length && !text)) return;
    var send = { text: text, total: images.length, taken: 0 };
    var steps = images.map(function (image) {
      return { image: image, send: send };
    });
    this.append(steps.concat({ send: send }));
  };

  /* Something that may let the line go on: output was parsed, a size applied, the terminal ready. */
  ImageLine.prototype.changed = function () {
    this.look();
  };

  /* The terminal disconnected, is sent its screen anew or changed its size. What that does to a
     prompt the line has pasted into is not known, so the line goes on only if it has not yet. */
  ImageLine.prototype.interrupted = function () {
    var phase = this.phase;
    if (!phase) return;
    if (phase.name === "label") {
      this.endWait();
    } else if (phase.name === "settling") {
      this.heldUntil = phase.due;
      if (this.steps.length) this.stop(SENTENCES.promptChanged);
      else this.finish();
    } else if (phase.name === "upload" || phase.name === "prompt") {
      if (this.pasted) {
        this.stop(SENTENCES.noLabel);
      } else if (phase.name === "prompt") {
        phase.previous = null;
        phase.agreed = false;
        /* The server forgets the hold of a terminal that disconnects. */
        if (this.holding) this.page.hold();
      }
    }
  };

  /* The page wrote something to the terminal that is not the line's own, typing included, but not
     what isReport() tells. */
  ImageLine.prototype.wrote = function () {
    if (this.phase && this.phase.name === "label") this.phase.wrote = true;
    if (this.missed) this.missed.searching = false;
  };

  /* Another session is shown. Ends everything without a word to the page and gives back the images
     that are not in the prompt. */
  ImageLine.prototype.drop = function () {
    this.missed = null;
    this.heldUntil = 0;
    this.progress = null;
    return imagesOf(this.halt());
  };

  /* Whether something the page writes now could come too soon for an image. That is so for a while
     after the line has ended, too, when it was interrupted. */
  ImageLine.prototype.isBusy = function () {
    return this.phase !== null || this.isHeld();
  };

  ImageLine.prototype.isSending = function () {
    return this.steps.some(function (step) {
      return !step.image;
    });
  };

  function imagesOf(steps) {
    return steps
      .filter(function (step) {
        return step.image;
      })
      .map(function (step) {
        return step.image;
      });
  }

  /* Whether the label of an image may still be on its way, and would be taken for the next image's,
     or has only just shown. */
  ImageLine.prototype.isHeld = function () {
    return this.clock.now() < this.heldUntil;
  };

  ImageLine.prototype.append = function (steps) {
    if (!steps.length) return;
    this.steps = this.steps.concat(steps);
    if (!this.phase) this.next(true);
  };

  /* Starts the first step. `clear`: a message may be written at once, because the page's last write
     is known to have done its work. */
  ImageLine.prototype.next = function (clear) {
    var step = this.steps[0];
    if (!step) {
      this.finish();
      return;
    }
    if (this.isHeld()) {
      this.enter({ name: "held", due: this.heldUntil });
      this.showProgress(step);
    } else if (step.image) {
      this.findPrompt(null);
      this.showProgress(step);
      this.look();
    } else if (clear) {
      this.write(step.send);
    } else {
      this.enter({ name: "ready", due: this.clock.now() + READY_WAIT_MS });
      this.look();
    }
  };

  ImageLine.prototype.enter = function (phase) {
    if (phase.path) this.holding = true;
    if (this.holding) this.page.hold();
    this.phase = phase;
    this.wakeAt(phase.due);
  };

  /* Sets the line's one timer; without `due` there is none. A browser counts whole milliseconds, so
     its timer can be a fraction of one early, and nothing else may come to look again. */
  ImageLine.prototype.wakeAt = function (due) {
    if (this.timer !== null) this.clock.clearTimeout(this.timer);
    this.timer = null;
    if (due === undefined) return;
    var self = this;
    this.timer = this.clock.setTimeout(
      function () {
        self.timer = null;
        if (self.clock.now() < due) self.wakeAt(due);
        else self.look();
      },
      Math.max(0, due - this.clock.now()),
    );
  };

  ImageLine.prototype.showProgress = function (step) {
    var send = step.send;
    this.sayUnderWay(
      step.image && send ? sendingSentence(send.taken + 1, send.total) : SENTENCES.sending,
    );
  };

  ImageLine.prototype.sayUnderWay = function (sentence) {
    if (sentence === this.progress) return;
    this.progress = sentence;
    this.page.status(sentence, true);
  };

  /* Reads the screen, if it can be read, and only then judges the time: a timer of a page asleep in
     the background fires late, with the label there. */
  ImageLine.prototype.look = function () {
    /* The page asks at every output, and finding its readiness can mean measuring its layout. */
    if (!this.phase && !(this.missed && this.missed.searching)) return;
    var readiness = this.page.readiness();
    var readable = readiness === "ready" || readiness === "noPaste";
    if (readable && this.findMissedLabel()) return;
    var phase = this.phase;
    if (!phase) return;
    if (phase.name === "held") {
      if (!this.isHeld()) this.next(false);
    } else if (phase.name === "ready") {
      if (readable) this.write(this.steps[0].send);
      else if (this.clock.now() >= phase.due) this.stop(noSteadyScreen(readiness));
    } else if (phase.name === "prompt") {
      this.lookForPrompt(phase, readiness);
    } else if (phase.name === "label") {
      this.lookForLabel(phase, readable);
    } else if (phase.name === "settling") {
      this.lookAgain(phase, readable);
    }
  };

  /* Looks for the prompt to upload the step's image for or, with its `path`, to paste that into. */
  ImageLine.prototype.findPrompt = function (path) {
    var now = this.clock.now();
    this.enter({
      name: "prompt",
      due: now + READY_WAIT_MS,
      sayAt: now + SAY_LOOKING_MS,
      path: path,
      previous: null,
      readAt: null,
      /* Whether the last two readings agreed. */
      agreed: false,
    });
  };

  /* Goes on at once when two readings in a row agree on a prompt. Whatever else the screen shows
     may still change, so only what it shows at the limit says why the line stops. */
  ImageLine.prototype.lookForPrompt = function (phase, readiness) {
    if (readiness === "noPaste") {
      this.stop(SENTENCES.noPaste);
      return;
    }
    var now = this.clock.now();
    var readable = readiness === "ready";
    if (readable && (!phase.previous || now >= phase.readAt + READING_GAP_MS)) {
      var reading = this.page.read();
      phase.agreed = !!phase.previous && sameReading(phase.previous, reading);
      phase.previous = reading;
      phase.readAt = now;
      if (phase.agreed && !reading.blank) {
        this.showProgress(this.steps[0]);
        if (phase.path) this.paste(phase.path, reading);
        else this.upload();
        return;
      }
    }
    if (now >= phase.due) {
      this.stop(readable && phase.agreed ? SENTENCES.noPrompt : noSteadyScreen(readiness));
      return;
    }
    var wakeAt = phase.due;
    if (now >= phase.sayAt) this.sayUnderWay(SENTENCES.looking);
    else wakeAt = phase.sayAt;
    if (readable) wakeAt = Math.min(wakeAt, phase.readAt + READING_GAP_MS);
    this.wakeAt(wakeAt);
  };

  ImageLine.prototype.upload = function () {
    var self = this;
    var phase = { name: "upload" };
    this.enter(phase);
    this.page.upload(this.steps[0].image, function (refusal, path) {
      if (self.phase !== phase) return;
      if (refusal) {
        self.stop(refusal);
        return;
      }
      self.findPrompt(path);
      self.look();
    });
  };

  ImageLine.prototype.paste = function (path, before) {
    this.missed = null;
    this.pasted = true;
    this.enter({
      name: "label",
      due: this.clock.now() + LABEL_WAIT_MS,
      before: before,
      wrote: false,
    });
    this.page.paste(path);
  };

  ImageLine.prototype.lookForLabel = function (phase, readable) {
    if (readable) {
      var reading = this.page.read();
      if (labelShown(phase.before, reading)) {
        if (reading.inView) this.toSubagent = true;
        this.labelled(this.steps[0].image, reading);
        return;
      }
    }
    if (this.clock.now() >= phase.due) this.endWait();
  };

  ImageLine.prototype.endWait = function () {
    this.missed = {
      image: this.steps[0].image,
      before: this.phase.before,
      searching: !this.phase.wrote,
    };
    this.heldUntil = this.phase.due;
    this.stop(SENTENCES.noLabel);
  };

  /* Whether the label of an image whose wait had ended shows after all. */
  ImageLine.prototype.findMissedLabel = function () {
    var missed = this.missed;
    if (!missed || !missed.searching) return false;
    var reading = this.page.read();
    if (!labelShown(missed.before, reading)) return false;
    this.missed = null;
    this.heldUntil = 0;
    if (this.labelled(missed.image, reading)) {
      this.progress = null;
      this.page.status(SENTENCES.lateLabel);
    }
    return true;
  };

  /* The image is in the prompt, so nothing has to send it any more. A step under way for another
     image starts anew after the pause, since the prompt has changed. */
  ImageLine.prototype.labelled = function (image, reading) {
    this.steps = this.steps.filter(function (step) {
      if (!step.image || step.image.id !== image.id) return true;
      if (step.send) step.send.taken += 1;
      return false;
    });
    /* A label that shows late finds the line released, and what it writes next goes with it. */
    if (this.steps.length) this.holding = true;
    this.enter({
      name: "settling",
      due: this.clock.now() + AFTER_LABEL_MS,
      shown: reading,
      repeated: false,
    });
    return this.page.taken(image);
  };

  /* The second look, which matters only to what the line itself writes next. */
  ImageLine.prototype.lookAgain = function (phase, readable) {
    var now = this.clock.now();
    if (now < phase.due) return;
    if (!this.steps.length) {
      this.finish();
    } else if (!readable) {
      if (now >= phase.due + READY_WAIT_MS) this.stop(SENTENCES.promptChanged);
      else this.wakeAt(phase.due + READY_WAIT_MS);
    } else if (labelHolds(phase.shown, this.page.read())) {
      this.next(true);
    } else if (phase.repeated) {
      this.stop(SENTENCES.promptChanged);
    } else {
      phase.repeated = true;
      phase.due = now + READING_GAP_MS;
      this.wakeAt(phase.due);
    }
  };

  /* For a Send without text called only while the screen can be read. */
  ImageLine.prototype.write = function (send) {
    /* Typing puts the cursor back into the prompt, Enter alone acts on the list. */
    if (!send.text && this.page.read().inList) {
      this.stop(SENTENCES.inAgentList);
      return;
    }
    this.steps.shift();
    this.missed = null;
    var phase = { name: "writing" };
    this.enter(phase);
    if (send.text) this.page.sendMessage(send.text);
    else this.page.pressEnter();
    this.page.ended(true);
    if (this.phase === phase) this.next(false);
  };

  /* Ends the line's work and returns the steps that were not done. */
  ImageLine.prototype.halt = function () {
    var steps = this.steps;
    this.steps = [];
    this.phase = null;
    this.pasted = false;
    this.toSubagent = false;
    this.wakeAt();
    if (this.holding) {
      this.holding = false;
      this.page.release();
    }
    return steps;
  };

  ImageLine.prototype.finish = function () {
    var note = this.toSubagent ? SENTENCES.toSubagent : null;
    this.halt();
    if (this.progress || note) {
      this.progress = null;
      this.page.status(note);
    }
    this.page.idle();
  };

  /* Stops the whole line: `reason` is one of the sentences or the server's refusal. */
  ImageLine.prototype.stop = function (reason) {
    var steps = this.halt();
    var images = imagesOf(steps);
    var last = steps.find(function (step) {
      return !step.image;
    });
    this.progress = null;
    if (images.length) this.page.kept(images, reason);
    this.page.status(last ? stoppedSentence(last.send, reason) : reason);
    if (last) this.page.ended(false);
    this.page.idle();
  };

  /* Why the line stops at its limit when it found no steady screen. */
  function noSteadyScreen(readiness) {
    return readiness === "disconnected" ? SENTENCES.notConnected : SENTENCES.unsteady;
  }

  /* What the status line says of a Send that stopped for `reason`. */
  function stoppedSentence(send, reason) {
    if (reason === SENTENCES.promptChanged || reason === SENTENCES.inAgentList) return reason;
    var notTaken = [
      SENTENCES.noLabel,
      SENTENCES.noPrompt,
      SENTENCES.unsteady,
      SENTENCES.notConnected,
    ].includes(reason);
    if (send.taken) return stoppedSendSentence(send.taken, notTaken ? null : reason);
    return reason === SENTENCES.noLabel ? SENTENCES.noLabelInSend : reason;
  }

  return {
    readPrompt: readPrompt,
    labelShown: labelShown,
    labelHolds: labelHolds,
    isReport: isReport,
    SENTENCES: SENTENCES,
    sendingSentence: sendingSentence,
    stoppedSendSentence: stoppedSendSentence,
    handedOver: handedOver,
    destination: destination,
    imageType: imageType,
    fits: fits,
    sendForm: sendForm,
    drawnSize: drawnSize,
    ImageIntake: ImageIntake,
    PendingImages: PendingImages,
    PasteKey: PasteKey,
    ImageLine: ImageLine,
  };
});
