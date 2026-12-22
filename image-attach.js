/* The page's rules for an image given to a session: what a paste or a drop holds, where an image
   goes, in what form, which images wait at the message box and what becomes of a Ctrl+V.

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

  var MAX_EDGE = 2000;
  var MAX_PENDING = 10;
  /* How long a Ctrl+V waits for the browser's paste before the key goes to the session. */
  var PASTE_KEY_WAIT_MS = 250;
  /* How long after that a paste still counts as the given-back key's own. */
  var LATE_PASTE_MS = 1000;

  var SENTENCES = {
    sending: "Sending image\u2026",
    noPrompt:
      "The session shows no prompt that can take an image. It may be showing a menu or its " +
      "transcript. Nothing was sent; your message and images are kept.",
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

  /* Whether the image of these bytes is sent "asIs" or has to be made "smaller", which also turns
     a type the server does not take into one it does. `limits` is `{maxBytes, types}`. */
  function sendForm(bytes, limits) {
    var taken = limits.types.indexOf(imageType(bytes)) >= 0 && bytes.length <= limits.maxBytes;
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
     as failed with `reason`, the others as waiting. */
  PendingImages.prototype.keep = function (kept, reason) {
    kept.forEach(function (entry, position) {
      var held = this.find(entry.id);
      if (!held) {
        held = { id: entry.id, image: entry.image };
        this.entries.push(held);
      }
      held.state = position === 0 ? "failed" : "waiting";
      held.reason = position === 0 ? reason : null;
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
  }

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
      this.giveBack();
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
    this.giveBack();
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

  /* What the emulator's active `buffer` shows of the prompt the cursor is in. `text` is the prompt
     text: the rows from the prompt's first, the nearest at or above the cursor's that does not start
     with a blank, down to the cursor, without any blanks, because a narrow terminal breaks a label at
     its own space. `blank`: nothing stands left of the cursor in its row, so this is no prompt that
     can take an image. `plain`: the cell left of the cursor has the default background, which the
     echo of a sent prompt has not. `underEcho`: one of the rows is a line under such an echo. */
  function readPrompt(buffer) {
    var cursorRow = buffer.baseY + buffer.cursorY;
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

  return {
    readPrompt: readPrompt,
    labelShown: labelShown,
    labelHolds: labelHolds,
    SENTENCES: SENTENCES,
    sendingSentence: sendingSentence,
    stoppedSendSentence: stoppedSendSentence,
    handedOver: handedOver,
    destination: destination,
    imageType: imageType,
    sendForm: sendForm,
    drawnSize: drawnSize,
    PendingImages: PendingImages,
    PasteKey: PasteKey,
  };
});
