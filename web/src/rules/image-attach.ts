/* The page's rules for an image given to a session: what a paste or a drop holds, where an image
   goes, in what form, in what order images are made ready, which wait at the message box, what
   becomes of a Ctrl+V, and the line in which images and a Send go into the prompt.

   Claude Code attaches an image whose path is pasted into its prompt and shows an image label,
   `[Image #N]`, for it. Whether it did can only be read from the terminal emulator's screen, and
   only while everything received has been parsed. */

import type { IBuffer, IBufferCell, IBufferLine } from "@xterm/xterm";
import type { BoardReply, ImageMediaType } from "../payloads.ts";

type ImageLimits = BoardReply["images"];

type HandedKind = "text" | "images" | "nothing";
type Handed<F> = { kind: HandedKind; images: F[] };

type ImageSource = "terminal" | "message-box" | "button";
type ImageDestination = "prompt" | "pending";
type Composing = {
  from: ImageSource;
  messageFocused: boolean;
  messageText: string;
  pending: number;
};

/* Called with a refusal, or with null and the result. */
type Done<T> = (refusal: string | null, result?: T) => void;
type Prepare<I> = (image: I, done: Done<I>) => void;
type Deliver<I> = (ready: I[], refusals: string[]) => void;
type Gesture<I> = { images: I[]; ready: I[]; refusals: string[]; deliver: Deliver<I> };

type PendingState = "waiting" | "sending" | "failed";
type PendingImage<I> = {
  id: number;
  image: I;
  state: PendingState;
  reason: string | null;
  mayBeInPrompt: boolean;
};

type Timer = number | ReturnType<typeof setTimeout>;
type Timers = {
  setTimeout: (callback: () => void, ms: number) => Timer;
  clearTimeout: (timer: Timer) => void;
};
type Clock = Timers & { now: () => number };

type TerminalKey = Pick<
  KeyboardEvent,
  "type" | "keyCode" | "ctrlKey" | "shiftKey" | "altKey" | "metaKey"
>;
type PasteAction = "text" | "images" | "ignore" | "leave";

/* The part of the emulator's buffer that a reading needs. */
type ScreenLine = Pick<IBufferLine, "translateToString"> & {
  getCell(x: number): Pick<IBufferCell, "isBgDefault"> | undefined;
};
type ScreenBuffer = Pick<IBuffer, "baseY" | "length" | "cursorX" | "cursorY"> & {
  getLine(y: number): ScreenLine | undefined;
};
type AgentList = { focused: number; first: number; last: number };
type PromptReading = {
  text: string;
  rows: string[];
  hiddenRows: number;
  questionOutOfView: boolean;
  tooLow: boolean;
  blank: boolean;
  plain: boolean;
  underEcho: boolean;
  inList: boolean;
};

type Readiness = "disconnected" | "wait" | "noPaste" | "ready";
type LinePage<I> = {
  readiness: () => Readiness;
  read: () => PromptReading;
  upload: (image: I, done: Done<string>) => (() => void) | void;
  makeRoom?: () => void;
  paste: (path: string) => void;
  sendMessage: (text: string) => void;
  pressEnter: () => void;
  hold: () => void;
  release: () => void;
  /* Only whether the answer is truthy counts. */
  taken: (image: I) => unknown;
  kept: (images: I[], reason: string) => void;
  resume?: (images: I[], text: string) => boolean;
  status: (sentence: string | null, underWay?: boolean) => void;
  replaceStatus: (said: string, sentence: string) => void;
  ended: (sent: boolean) => void;
  idle: () => void;
};

type LineSend = { text: string; total: number; taken: number };
type LineStep<I> = { image: I; send: LineSend | null } | { image?: undefined; send: LineSend };

type PromptPhase = {
  name: "prompt";
  due: number;
  sayAt: number;
  path: string | null;
  previous: PromptReading | null;
  readAt: number | null;
  agreed: boolean;
};
type LabelPhase = {
  name: "label";
  due: number;
  end: number;
  before: PromptReading;
  readableMs: number;
  readableAt: number | null;
  wrote: boolean;
  path?: undefined;
};
type SettlingPhase = {
  name: "settling";
  due: number;
  end: number;
  repeated: boolean;
  path?: undefined;
};
type UploadPhase = {
  name: "upload";
  due: number;
  cancel: (() => void) | null;
  path?: undefined;
};
type LinePhase =
  | PromptPhase
  | UploadPhase
  | LabelPhase
  | SettlingPhase
  | { name: "ready"; due: number; path?: undefined }
  | { name: "writing"; due?: undefined; path?: undefined };
type MissedImage<I> = {
  image: I;
  before: PromptReading;
  send: LineSend | null;
  steps: LineStep<I>[];
  wrote: boolean;
  end: number;
  said: string;
};

/* A label as it ends the prompt text, which holds no blanks. */
var LABEL_AT_END = /\[Image#\d+\]$/;
/* The mark of the lines Claude Code prints under the echo of a sent prompt. */
var UNDER_ECHO = /^\s*⎿/;
/* A row of the agent list, the main session and a subagent below the prompt. */
var AGENT_ROW = /^[❯\s]\s[●◯]\s\S/;
var MAIN_ROW = /^[❯\s]\s[●◯]\smain\s*$/;
/* What the empty prompt of a subagent's view shows, without blanks. */
var AGENT_PLACEHOLDER = /^❯Message@[^…]+…$/;
/* The rule above and below the prompt box. */
var BOX_RULE = /^─{3,}\s*$/;
/* The rule above a prompt box that is too small for its draft, with the number of the draft's rows
   that are out of view above it. */
var CUT_OFF_RULE = /^─── ↑ (\d+) more ─+\s*$/;
/* The rule above a prompt box with a name in it. */
var NAMED_RULE = /^─{3,} \S.* ─+\s*$/;
/* What lies over the conversation's last row while a question waits below the view. */
var QUESTION_OVERLAY = /\sWaiting for your answer(?: \(ctrl\+end\))? ↓\s/;

/* Where the text of a prompt starts, behind its mark. */
var PROMPT_TEXT_COLUMN = 2;

var MAX_EDGE = 2000;
var MAX_PENDING = 10;
/* How long a Ctrl+V waits for the browser's paste before the key goes to the session. */
var PASTE_KEY_WAIT_MS = 250;
/* How long after that a paste still counts as the given-back key's own. */
var LATE_PASTE_MS = 1000;
/* The keyCode of V, which is the same with Caps Lock and in a layout of another script. */
var V_KEY = 86;
/* For how long the screen can be read without a pasted path's label before the session counts as
   not having taken the image. */
var LABEL_WAIT_MS = 10000;
/* The whole wait for a label from the paste, readable or not. This and UPLOAD_LIMIT_MS each stay
   under the 120 seconds for which the server keeps a hold on the prompt that is not renewed. */
var LABEL_LIMIT_MS = 60000;
/* Between two looks for a label while nothing else makes the line look. */
var LABEL_LOOK_MS = 250;
/* The most that counts as readable between two looks: a page asleep in the background does not
   look, and what it missed is not yet on its screen when it wakes. */
var LABEL_LOOK_COUNTS_MS = 1000;
var UPLOAD_LIMIT_MS = 90000;
/* How long the line waits for a terminal that can be read. */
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
/* The emulator's mouse reports in SGR form: scrolling and clicking are no input to the prompt. */
var MOUSE_REPORTS = /^(?:\x1b\[<\d+;\d+;\d+[Mm])+$/;

var LABEL_LIMIT_WORDS =
  LABEL_LIMIT_MS === 60000 ? "a minute" : LABEL_LIMIT_MS / 1000 + " seconds";
var LOOK_FOR_LABEL = "look for [Image #N] in the terminal. ";
var NOT_SEEN = "The board did not see it within " + LABEL_WAIT_MS / 1000 + " seconds";
var NO_LABEL =
  "Image not confirmed: " +
  LOOK_FOR_LABEL +
  NOT_SEEN +
  ", but it may be in the session's prompt. ";
var COULD_NOT_CHECK =
  "Image not confirmed: " +
  LOOK_FOR_LABEL +
  "The board could not check whether the session took it. ";
var QUESTION_OUT_OF_VIEW = "The session is waiting for your answer, out of view";
var ANSWER_THEN = QUESTION_OUT_OF_VIEW + ". Scroll down in the terminal and answer it, then ";
var QUESTION_BEFORE_PASTE = ANSWER_THEN + "send again.";
var QUESTION_AFTER_PASTE =
  "Image not confirmed: " + LOOK_FOR_LABEL + QUESTION_OUT_OF_VIEW + ". ";
var TOO_LOW = "The terminal is too low to show the session's prompt";
var MAKE_ROOM_THEN = TOO_LOW + ". Close the keyboard or make the terminal taller, then ";
var TOO_LOW_BEFORE_PASTE = MAKE_ROOM_THEN + "send again.";
var TOO_LOW_AFTER_PASTE = "Image not confirmed: " + LOOK_FOR_LABEL + TOO_LOW + ". ";
var GOES_OUT_UNLESS_MORE_TYPED =
  "Your message was not sent; it and your images are kept. If the label shows within " +
  LABEL_LIMIT_WORDS +
  " and nothing more is typed or changed, they go out by themselves.";
var REMOVE_IF_THERE =
  "It is kept at the message box; if the label is there, remove the image here.";

var SENTENCES = {
  uploading: "Uploading image\u2026",
  waiting: "Waiting for the session\u2026",
  looking: "Looking for the session's prompt\u2026",
  noPrompt:
    "The board found no prompt at the terminal's cursor that can take an image. Close what is " +
    "open there, or type something if the prompt's last line is empty, then send again. " +
    "Nothing was sent; your message and images are kept.",
  unsteady:
    "The session's screen kept changing for " +
    READY_WAIT_MS / 1000 +
    " seconds, so the board could not find its " +
    "prompt. Send again when it is calm. Nothing was sent; your message and images are kept.",
  notConnected:
    "The terminal is not connected to the session. Send again when it shows the session. " +
    "Nothing was sent; your message and images are kept.",
  noLabelInSend:
    NO_LABEL +
    "Your message was not sent; it and your images are kept. If the label shows within " +
    LABEL_LIMIT_WORDS +
    " and nothing is typed or changed, they go out by themselves.",
  noLabel: NO_LABEL + "The image is kept at the message box.",
  uploadTooSlow:
    "The image could not be uploaded within " +
    UPLOAD_LIMIT_MS / 1000 +
    " seconds. The connection may be too slow. Nothing was sent; your message and images are kept.",
  couldNotCheckInSend: COULD_NOT_CHECK + GOES_OUT_UNLESS_MORE_TYPED,
  couldNotCheck: COULD_NOT_CHECK + REMOVE_IF_THERE,
  questionBeforePaste:
    QUESTION_BEFORE_PASTE + " Nothing was sent; your message and images are kept.",
  questionAfterPasteInSend: QUESTION_AFTER_PASTE + GOES_OUT_UNLESS_MORE_TYPED,
  questionAfterPaste: QUESTION_AFTER_PASTE + REMOVE_IF_THERE,
  tooLowBeforePaste:
    TOO_LOW_BEFORE_PASTE + " Nothing was sent; your message and images are kept.",
  tooLowAfterPasteInSend: TOO_LOW_AFTER_PASTE + GOES_OUT_UNLESS_MORE_TYPED,
  tooLowAfterPaste: TOO_LOW_AFTER_PASTE + REMOVE_IF_THERE,
  stillNotConfirmed:
    "Image still not confirmed: " +
    LOOK_FOR_LABEL +
    "The board stopped watching for it, so nothing goes out by itself any more. Your message " +
    "was not sent; it and your images are kept.",
  messageKept: "Your message was not sent; it is kept.",
  mayBeInPrompt:
    "This image may already be in the session's prompt: look at the terminal for [Image #N]. " +
    "Nothing was sent. Send again to attach it once more, or send the text alone.",
  mayBeInPromptNoText:
    "This image may already be in the session's prompt: look at the terminal for [Image #N]. " +
    "Nothing was sent. Send again to attach it once more, or remove it here.",
  promptChanged:
    "The image's label showed, then the prompt changed. Nothing more was sent; look at the " +
    "terminal.",
  inAgentList:
    "The images are in the prompt, but the cursor is in the list of agents below it, where " +
    "Enter would not send them. Press Escape in the terminal, then Enter.",
  lateLabel: "The session took the image after all. It is in the prompt.",
  noPaste: "the session's program takes no paste at the moment",
  notRegistered: "a session that has not registered yet takes no images",
  tooMany: "at most " + MAX_PENDING + " images can wait at the message box",
  unreadable: "this browser cannot read the image",
  tooLarge: "the image is larger than 5 MiB, even when made smaller",
};

/* The status of a Send while it uploads its image `position` of `total`. */
function uploadingSentence(position: number, total: number): string {
  return "Uploading image " + position + " of " + total + "\u2026";
}

/* Whether a failed image's `reason` leaves open that the session has it. */
function isUnconfirmed(reason: string | null): boolean {
  return (
    reason === SENTENCES.noLabel ||
    reason === SENTENCES.couldNotCheck ||
    reason === SENTENCES.questionAfterPaste ||
    reason === SENTENCES.tooLowAfterPaste
  );
}

function imagesInPrompt(taken: number): string {
  var there = taken === 1 ? "1 image is" : taken + " images are";
  return there + " already in the session's prompt";
}

/* Why a Send stopped after `taken` of its images were in the prompt, with others still to go.
   `reason` is one of SENTENCES or the server's refusal. */
function stoppedSendSentence(taken: number, reason: string): string {
  return (
    "The message was not sent. " +
    imagesInPrompt(taken) +
    "; the others are kept here. " +
    nextImageSentence(reason)
  );
}

/* What a Send says that stops with all its images in the prompt and only its message left.
   `remedyThen` leads up to what sends it: without a text the message box is empty, and Send does
   nothing. */
function unsentMessageSentence(send: LineSend, remedyThen: string): string {
  if (send.text) {
    var inPrompt = imagesInPrompt(send.taken) + ". ";
    return SENTENCES.messageKept + " " + inPrompt + remedyThen + "send again.";
  }
  var were = send.taken === 1 ? "was" : "were";
  return (
    imagesInPrompt(send.taken) +
    ", but " +
    were +
    " not sent. " +
    remedyThen +
    "press Enter in the terminal."
  );
}

/* What `reason` says of the first image a Send did not get into the prompt. */
function nextImageSentence(reason: string): string {
  var lookForIts = "look for its [Image #N] in the terminal. ";
  function notConfirmed(why: string, nothingIs: string): string {
    return (
      "The next one is not confirmed: " +
      lookForIts +
      why +
      ". If its label shows within " +
      LABEL_LIMIT_WORDS +
      " and " +
      nothingIs +
      " typed or changed, the rest goes out by itself."
    );
  }
  switch (reason) {
    case SENTENCES.noLabel:
      return notConfirmed(NOT_SEEN, "nothing is");
    case SENTENCES.couldNotCheck:
      return notConfirmed(
        "The board could not check whether the session took it",
        "nothing more is",
      );
    case SENTENCES.questionAfterPaste:
      return notConfirmed(QUESTION_OUT_OF_VIEW, "nothing more is");
    case SENTENCES.tooLowAfterPaste:
      return notConfirmed(TOO_LOW, "nothing more is");
    case SENTENCES.tooLowBeforePaste:
      return TOO_LOW_BEFORE_PASTE;
    case SENTENCES.questionBeforePaste:
      return QUESTION_BEFORE_PASTE;
    case SENTENCES.stillNotConfirmed:
      return (
        "The next one is still not confirmed: " +
        lookForIts +
        "The board stopped watching for it, so nothing goes out by itself any more."
      );
    case SENTENCES.noPrompt:
      return "The board found no prompt at the terminal's cursor for the next one.";
    case SENTENCES.unsteady:
      return (
        "The session's screen kept changing for " +
        READY_WAIT_MS / 1000 +
        " seconds, so the board could not find its prompt for the next one."
      );
    case SENTENCES.notConnected:
      return "The terminal is not connected to the session.";
    case SENTENCES.uploadTooSlow:
      return "The next one could not be uploaded within " + UPLOAD_LIMIT_MS / 1000 + " seconds.";
    default:
      return reason;
  }
}

/* What a paste, or with `dropped` a drop, holds. `handed` is `{text, files: [{type}]}`. A paste
   with plain text is text whatever else it holds; a dragged picture may carry its address as
   text, so of a drop only the files count. */
function handedOver<F extends { type: string }>(
  handed: { text: string; files: F[] },
  dropped?: boolean,
): Handed<F> {
  if (!dropped && handed.text) return { kind: "text", images: [] };
  var images = handed.files.filter(function (file) {
    return file.type.startsWith("image/");
  });
  return { kind: images.length ? "images" : "nothing", images: images };
}

/* Where an image goes: straight into the "prompt" or to the "pending" images at the message box.
   `from` is "terminal", "message-box" or "button"; `pending` counts the pending images. */
function destination(input: Composing): ImageDestination {
  if (input.from === "terminal") return "prompt";
  if (input.from === "message-box") return "pending";
  var composing = input.messageFocused || input.messageText !== "" || input.pending > 0;
  return composing ? "pending" : "prompt";
}

function holds(bytes: Uint8Array, at: number, signature: string): boolean {
  for (var i = 0; i < signature.length; i++) {
    if (bytes[at + i] !== signature.charCodeAt(i)) return false;
  }
  return true;
}

/* The type the first bytes of an image say it has, or null. */
function imageType(bytes: Uint8Array): ImageMediaType | null {
  if (holds(bytes, 0, "\x89PNG\r\n\x1a\n")) return "image/png";
  if (holds(bytes, 0, "\xff\xd8\xff")) return "image/jpeg";
  if (holds(bytes, 0, "GIF87a") || holds(bytes, 0, "GIF89a")) return "image/gif";
  if (holds(bytes, 0, "RIFF") && holds(bytes, 8, "WEBP")) return "image/webp";
  return null;
}

/* Whether the server takes an image of `size` bytes. `limits` is `{maxBytes, types}`. */
function fits(size: number, limits: ImageLimits): boolean {
  return size <= limits.maxBytes;
}

/* Whether the image of these bytes is sent "asIs" or has to be made "smaller", which also turns
   a type the server does not take into one it does. */
function sendForm(bytes: Uint8Array, limits: ImageLimits): "asIs" | "smaller" {
  var type = imageType(bytes);
  var taken =
    type !== null && limits.types.indexOf(type) >= 0 && fits(bytes.length, limits);
  return taken ? "asIs" : "smaller";
}

/* The size at which an image of `width` by `height` is drawn to make it smaller. */
function drawnSize(width: number, height: number): { width: number; height: number } {
  var scale = Math.min(1, MAX_EDGE / Math.max(width, height));
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
  };
}

/* The images given to the page that are not ready yet. They are made ready one at a time, because
   a decoded image is large, and handed on gesture by gesture in the order given, however long one
   takes. `prepare(image, done)` calls `done(refusal, ready)` with one of the two. */
class ImageIntake<I> {
  prepare: Prepare<I>;
  gestures: Gesture<I>[];

  constructor(prepare: Prepare<I>) {
    this.prepare = prepare;
    this.gestures = [];
  }

  /* Takes the images of one paste, drop or choice of files, and calls `deliver(ready, refusals)`
     once each of them is ready or refused. */
  give(images: I[], deliver: Deliver<I>): void {
    this.gestures.push({ images: images.slice(), ready: [], refusals: [], deliver: deliver });
    if (this.gestures.length === 1) this.prepareNext();
  }

  /* Whether images are being made ready. A message sent now would overtake them. */
  isBusy(): boolean {
    return this.gestures.length > 0;
  }

  /* Another session is shown: nothing given so far is delivered. */
  drop(): void {
    this.gestures = [];
  }

  prepareNext(): void {
    var self = this;
    var gesture = this.gestures[0];
    if (!gesture) return;
    if (!gesture.images.length) {
      this.gestures.shift();
      gesture.deliver(gesture.ready, gesture.refusals);
      this.prepareNext();
      return;
    }
    this.prepare(gesture.images.shift()!, function (refusal, ready) {
      if (self.gestures[0] !== gesture) return;
      if (refusal) gesture.refusals.push(refusal);
      else gesture.ready.push(ready!);
      self.prepareNext();
    });
  }
}

/* The pending images of one session, in the order they were given to the page. Each is an entry
   `{id, image, state, reason, mayBeInPrompt}`: `image` is the page's own value, `state` "waiting",
   "sending" or "failed", `reason` says why it failed, and `mayBeInPrompt` marks an image of which
   the board could not confirm that the session took it, until warnBeforeSend() or a new try. */
class PendingImages<I> {
  entries: PendingImage<I>[];
  lastId: number;

  constructor() {
    this.entries = [];
    this.lastId = 0;
  }

  /* An entry for `image` that is not among the pending ones. It fixes the image's place in the
     order for an image that goes straight into the prompt and may still have to be kept. */
  enter(image: I): PendingImage<I> {
    this.lastId += 1;
    return {
      id: this.lastId,
      image: image,
      state: "waiting",
      reason: null,
      mayBeInPrompt: false,
    };
  }

  /* Adds what fits and returns the images that did not. */
  add(images: I[]): I[] {
    var fitting = Math.max(0, MAX_PENDING - this.entries.length);
    images.slice(0, fitting).forEach(function (this: PendingImages<I>, image) {
      this.entries.push(this.enter(image));
    }, this);
    return images.slice(fitting);
  }

  /* Keeps the entries whose images the session did not take, however many are pending: the first
     as failed with `reason`, if there is one, the others as waiting. */
  keep(kept: { id: number; image: I }[], reason?: string | null): void {
    kept.forEach(function (this: PendingImages<I>, entry, position) {
      var held = this.find(entry.id);
      if (!held) {
        held = {
          id: entry.id,
          image: entry.image,
          state: "waiting",
          reason: null,
          mayBeInPrompt: false,
        };
        this.entries.push(held);
      }
      var failed = position === 0 && !!reason;
      held.state = failed ? "failed" : "waiting";
      held.reason = failed ? reason! : null;
      if (failed && isUnconfirmed(held.reason)) held.mayBeInPrompt = true;
    }, this);
    this.entries.sort(function (a, b) {
      return a.id - b.id;
    });
  }

  /* Puts entries that list() gave back in front of any added since, each as it was. */
  putBack(entries: PendingImage<I>[]): void {
    this.entries = entries.concat(this.entries);
  }

  sending(id: number): void {
    var entry = this.find(id);
    if (!entry) return;
    entry.state = "sending";
    entry.reason = null;
    entry.mayBeInPrompt = false;
  }

  /* Whether the user has to be warned that a Send could attach an image twice. It answers so once
     for each image, so the next press of Send goes through. */
  warnBeforeSend(): boolean {
    var marked = this.entries.filter(function (entry) {
      return entry.mayBeInPrompt;
    });
    marked.forEach(function (entry) {
      entry.mayBeInPrompt = false;
    });
    return marked.length > 0;
  }

  /* The entry removed, or null when `id` is not pending. */
  remove(id: number): PendingImage<I> | null {
    var entry = this.find(id);
    if (!entry) return null;
    this.entries.splice(this.entries.indexOf(entry), 1);
    return entry;
  }

  /* The entries removed. */
  clear(): PendingImage<I>[] {
    return this.entries.splice(0);
  }

  list(): PendingImage<I>[] {
    return this.entries.map(function (entry) {
      return { ...entry };
    });
  }

  find(id: number): PendingImage<I> | null {
    return (
      this.entries.find(function (entry) {
        return entry.id === id;
      }) || null
    );
  }
}

/* What becomes of a Ctrl+V that the page turns into the browser's paste. Each press ends in one
   way: the paste holds text or images, or `giveBack()` passes the key on to the session. */
class PasteKey {
  giveBack: () => void;
  setTimer: Timers["setTimeout"];
  clearTimer: Timers["clearTimeout"];
  waitTimer: Timer | null;
  lateTimer: Timer | null;
  givingBack: boolean;
  withheld: boolean;

  constructor(giveBack: () => void, options?: Partial<Timers>) {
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

  /* Takes every key event of the terminal and answers whether the emulator must not see it: a
     Ctrl+V as a whole, or the program could get a release without its press. The key given back
     passes. */
  withholds(event: TerminalKey): boolean {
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
  }

  press(): void {
    this.otherKey();
    var self = this;
    this.waitTimer = this.setTimer(function () {
      self.waitTimer = null;
      self.giveUpWaiting();
    }, PASTE_KEY_WAIT_MS);
  }

  /* Called before any other key is let through, so that the session gets the keys in order. */
  otherKey(): void {
    if (this.waitTimer === null) return;
    this.cancel();
    this.giveUpWaiting();
  }

  /* Takes the kind handedOver() gave for a `paste` event and answers what the page does with the
     event: handle its "text" or "images", "ignore" it (stop it), or "leave" it alone. */
  pasted(kind: HandedKind): PasteAction {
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
  }

  /* Ends a wait without giving the key back, for a terminal that closes or loses the focus. */
  cancel(): void {
    if (this.waitTimer === null) return;
    this.clearTimer(this.waitTimer);
    this.waitTimer = null;
  }

  giveUpWaiting(): void {
    var self = this;
    this.forgetLatePaste();
    this.lateTimer = this.setTimer(function () {
      self.lateTimer = null;
    }, LATE_PASTE_MS);
    this.returnKey();
  }

  returnKey(): void {
    this.givingBack = true;
    try {
      this.giveBack();
    } finally {
      this.givingBack = false;
    }
  }

  forgetLatePaste(): void {
    if (this.lateTimer === null) return;
    this.clearTimer(this.lateTimer);
    this.lateTimer = null;
  }
}

/* The whole row `y`, or up to the cell `end`. The cut is left to the emulator because a wide
   character is one character in two cells. */
function rowText(buffer: ScreenBuffer, y: number, end?: number): string {
  var line = buffer.getLine(y);
  return line ? line.translateToString(false, 0, end) : "";
}

function withoutBlanks(text: string): string {
  return text.replace(/\s/g, "");
}

function startsWithText(row: string): boolean {
  return /^\S/.test(row);
}

/* The agent list at the end of the screen with the prompt box above it, or null. Only the shape
   measured on real Claude Code is known, a list of `main` and one subagent; any other is null.
   `focused` is the list's row with the focus, or -1; `first` and `last` are the prompt's rows. */
function findAgentList(buffer: ScreenBuffer): AgentList | null {
  var top = buffer.baseY;
  var end = buffer.length - 1;
  while (end >= top && !rowText(buffer, end).trim()) end--;

  var main = end - 1;
  var last = main - 4;
  if (last <= top) return null;

  if (!MAIN_ROW.test(rowText(buffer, main)) || !AGENT_ROW.test(rowText(buffer, end))) return null;
  var focused = [main, end].filter(function (y) {
    return rowText(buffer, y).charAt(0) === "❯";
  });
  if (focused.length > 1) return null;

  if (rowText(buffer, main - 1).trim()) return null;
  if (!/^\s\s\S/.test(rowText(buffer, main - 2))) return null;
  if (!BOX_RULE.test(rowText(buffer, main - 3))) return null;

  var first = last;
  while (first > top && !startsWithText(rowText(buffer, first))) first--;
  if (first === top || rowText(buffer, first).charAt(0) !== "❯") return null;
  if (rowText(buffer, first - 1).charAt(0) !== "─") return null;

  return { focused: focused.length ? focused[0] : -1, first: first, last: last };
}

/* The prompt while the agent list below it has the focus. Claude Code still puts a paste into the
   prompt then, but the cursor stands in the list, so the whole prompt box is read. */
function readPromptAboveList(buffer: ScreenBuffer, list: AgentList): PromptReading {
  var rows: string[] = [];
  var underEcho = false;
  for (var y = list.first; y <= list.last; y++) {
    var row = rowText(buffer, y);
    if (UNDER_ECHO.test(row)) underEcho = true;
    rows.push(withoutBlanks(row));
  }
  if (AGENT_PLACEHOLDER.test(rows.join(""))) rows = ["❯"];
  return {
    text: rows.join(""),
    rows: rows,
    hiddenRows: 0,
    questionOutOfView: false,
    tooLow: false,
    blank: false,
    plain: !!buffer.getLine(list.first)!.getCell(0)!.isBgDefault(),
    underEcho: underEcho,
    inList: true,
  };
}

/* How many rows of the draft are out of view above the prompt box whose upper rule is the row
   `rule`, with the cursor in the box, or 0 when that is no such rule. */
function rowsCutOff(buffer: ScreenBuffer, rule: number, cursorRow: number): number {
  var cut = CUT_OFF_RULE.exec(rowText(buffer, rule));
  if (!cut || rule === cursorRow) return 0;
  var below = cursorRow + 1;
  while (below < buffer.length && !startsWithText(rowText(buffer, below))) below++;
  return BOX_RULE.test(rowText(buffer, below)) ? Number(cut[1]) : 0;
}

/* Whether a question waits below a view that is scrolled up. The prompt box is gone then, and the
   cursor stands in the first two columns of the screen's last row, left of any prompt's text. The
   overlay lies over that row and has a background of its own, which the same words in the
   conversation have not. */
function hasQuestionOutOfView(buffer: ScreenBuffer, cursorRow: number): boolean {
  if (buffer.cursorX > 1 || cursorRow !== buffer.length - 1) return false;
  var overlay = QUESTION_OVERLAY.exec(rowText(buffer, cursorRow));
  if (!overlay) return false;
  /* A wide character left of the overlay is one character in two cells. */
  var x = overlay.index + 1;
  while (rowText(buffer, cursorRow, x).length < overlay.index + 1) x++;
  var cell = buffer.getLine(cursorRow)!.getCell(x);
  return !!cell && !cell.isBgDefault();
}

/* Whether the screen ends at the upper rule of the prompt box. The program then keeps the cursor in
   the last row, on the rule, at the column it has in the prompt. Behind a printed line of the same
   look the cursor stands at the line's end or at the start of a row. */
function isTooLow(buffer: ScreenBuffer, cursorRow: number): boolean {
  if (cursorRow !== buffer.length - 1) return false;
  var row = rowText(buffer, cursorRow);
  if (!BOX_RULE.test(row) && !CUT_OFF_RULE.test(row) && !NAMED_RULE.test(row)) return false;
  return buffer.cursorX >= PROMPT_TEXT_COLUMN && buffer.cursorX < row.trimEnd().length;
}

/* A reading of a screen without the prompt, for the reason that `why` names. */
function withoutPrompt(
  why: Partial<Pick<PromptReading, "questionOutOfView" | "tooLow">>,
): PromptReading {
  return {
    text: "",
    rows: [],
    hiddenRows: 0,
    questionOutOfView: false,
    tooLow: false,
    blank: false,
    plain: false,
    underEcho: false,
    inList: false,
    ...why,
  };
}

/* What the emulator's active `buffer` shows of the prompt the cursor is in, or of the one above the
   agent list when that has the focus. `text` is the prompt text: the rows from the prompt's first,
   the nearest at or above the cursor's that does not start with a blank, down to the cursor, or the
   whole prompt above a focused list, without any blanks, because a narrow terminal breaks a label
   at its own space. `rows` are the rows of that text and `hiddenRows` says how many more the draft
   has above them, out of view. `questionOutOfView`: a question waits below the view, and there is
   no prompt to read. `tooLow`: neither is there on a screen that ends above the prompt's first row.
   `blank`: nothing stands left of the cursor in its row, so this is no prompt
   that can take an image. `plain`: the cell left of the cursor, or the prompt's mark above a
   focused list, has the default background, which the echo of a sent prompt has not. `underEcho`:
   one of the rows is a line under such an echo. `inList`: the agent list has the focus, which no
   comparison of readings uses, because the focus may move between two readings. */
function readPrompt(buffer: ScreenBuffer): PromptReading {
  var cursorRow = buffer.baseY + buffer.cursorY;
  var list = findAgentList(buffer);
  if (list && list.focused === cursorRow && buffer.cursorX === 0) {
    return readPromptAboveList(buffer, list);
  }

  if (hasQuestionOutOfView(buffer, cursorRow)) {
    return withoutPrompt({ questionOutOfView: true });
  }
  if (isTooLow(buffer, cursorRow)) return withoutPrompt({ tooLow: true });

  var first = cursorRow;
  while (first > 0 && !startsWithText(rowText(buffer, first))) first--;

  var hiddenRows = rowsCutOff(buffer, first, cursorRow);
  if (hiddenRows) first++;

  var rows: string[] = [];
  var underEcho = false;
  for (var y = first; y <= cursorRow; y++) {
    var row = rowText(buffer, y);
    if (UNDER_ECHO.test(row)) underEcho = true;
    rows.push(withoutBlanks(y < cursorRow ? row : rowText(buffer, y, buffer.cursorX)));
  }

  var line = buffer.getLine(cursorRow);
  var left = line && buffer.cursorX > 0 ? line.getCell(buffer.cursorX - 1) : null;
  return {
    text: rows.join(""),
    rows: rows,
    hiddenRows: hiddenRows,
    questionOutOfView: false,
    tooLow: false,
    blank: !rowText(buffer, cursorRow, buffer.cursorX).trim(),
    plain: !!left && !!left.isBgDefault(),
    underEcho: underEcho,
    inList: false,
  };
}

/* The texts of two readings from the first row of the draft that both show. Without rows out of view
   they are the whole texts. What is added at the end of a draft leaves the rows before its last word
   as they are, so a row keeps its place in the draft when the box moves on. */
function comparedTexts(before: PromptReading, now: PromptReading): [string, string] {
  var top = Math.max(before.hiddenRows, now.hiddenRows);
  function from(reading: PromptReading): string {
    return reading.rows.slice(top - reading.hiddenRows).join("");
  }
  return [from(before), from(now)];
}

/* Whether the screen of `reading` shows a prompt that can take an image. */
function takesImage(reading: PromptReading): boolean {
  return !reading.blank && !reading.questionOutOfView && !reading.tooLow;
}

/* Why a line that found no prompt in `reading` stops, before and after its paste, or null when the
   screen does not say where the prompt is. */
function promptOutOfSight(
  reading: PromptReading,
): { beforePaste: string; afterPaste: string } | null {
  if (reading.questionOutOfView) {
    return {
      beforePaste: SENTENCES.questionBeforePaste,
      afterPaste: SENTENCES.questionAfterPaste,
    };
  }
  if (reading.tooLow) {
    return {
      beforePaste: SENTENCES.tooLowBeforePaste,
      afterPaste: SENTENCES.tooLowAfterPaste,
    };
  }
  return null;
}

/* Whether a new label stands at the cursor in the reading `now` that was not there in `before`.
   The label's number says nothing: it goes on after `/clear`, and it jumps. */
function labelShown(before: PromptReading, now: PromptReading): boolean {
  if (!takesImage(before) || !takesImage(now)) return false;
  if (!now.plain || now.underEcho) return false;
  var [was, is] = comparedTexts(before, now);
  return was !== "" && is.length > was.length && is.startsWith(was) && LABEL_AT_END.test(is);
}

/* The second look: whether the prompt of the reading `now` still holds what it held in `shown`,
   the reading in which the label had shown. Text typed behind the label does no harm. */
function labelHolds(shown: PromptReading, now: PromptReading): boolean {
  var [was, is] = comparedTexts(shown, now);
  return was !== "" && is.startsWith(was);
}

function sameReading(a: PromptReading, b: PromptReading): boolean {
  return (
    a.text === b.text &&
    a.hiddenRows === b.hiddenRows &&
    a.questionOutOfView === b.questionOutOfView &&
    a.tooLow === b.tooLow &&
    a.blank === b.blank &&
    a.plain === b.plain &&
    a.underEcho === b.underEcho
  );
}

/* Whether `data`, which the emulator hands over for the session, is its own report or mouse reports
   and not typed or pasted input. A report changes nothing in the prompt. */
function isReport(data: string): boolean {
  return REPORT.test(data) || MOUSE_REPORTS.test(data);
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
   - `upload(image, done)`, which calls `done(refusal, path)` with one of the two and returns a
     function that cancels the upload, or nothing;
   - `makeRoom()`, which may be left out: the terminal is too low to show the prompt a Send with
     images waits for. Called again at each such reading. The page gives the terminal what room it
     can without the user, and changed() follows once that is there;
   - `paste(path)`, `sendMessage(text)` and `pressEnter()`;
   - `hold()`: nothing else is to be written into the prompt from now on; called again for each
     further step and at each interruption, which renews it. `release()`: the line that held
     has ended, once for all its calls of `hold()`;
   - `taken(image)`: its label has shown; answers whether the image was at the message box;
   - `kept(images, reason)`: these are pending images now, the first failed with the reason;
   - `resume(images, text)`, which may be left out: the label of the first of `images` has shown
     after its Send had stopped, and these are the images that Send still had to put into the
     prompt. Answers whether the page still holds just them and `text`, and so lets the line finish
     that Send, which then is under way again until `ended`;
   - `status(sentence, underWay)`, or null when there is nothing more to say; `underWay` when the
     sentence is about work that goes on;
   - `replaceStatus(said, sentence)`: shows `sentence` if `said` is still what status() was last
     given;
   - `ended(sent)`: the Send is over;
   - `idle()`: the line has ended. */
class ImageLine<I extends { id: number }> {
  page: LinePage<I>;
  clock: Clock;
  steps: LineStep<I>[];
  phase: LinePhase | null;
  timer: Timer | null;
  progress: string | null;
  shown: PromptReading | null;
  interruptedSinceShown: boolean;
  holding: boolean;
  missed: MissedImage<I> | null;

  constructor(page: LinePage<I>, clock: Clock) {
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
    /* The reading in which the last label had shown, while the line's images are in the prompt, or
       null. After an interruption nothing more is written unless the prompt still holds it. */
    this.shown = null;
    this.interruptedSinceShown = false;
    /* Whether the line holds the prompt, from before it reads it for a path to paste until it
       ends. */
    this.holding = false;
    /* The last image whose wait ended without a label, until the line's next write and at most
       until `end`: `steps` are those of its `send` that were not done, `wrote` says whether
       something else was written to the terminal since, which leaves that Send unfinished, and
       `said` is what the page was told at the stop. */
    this.missed = null;
  }

  pasteImages(images: I[]): void {
    this.append(
      images.map(function (image) {
        return { image: image, send: null };
      }),
    );
  }

  /* Without text the images are sent with Enter. Does nothing while another Send is in the line. */
  send(images: I[], text: string): void {
    if (this.isSending() || (!images.length && !text)) return;
    var send = { text: text, total: images.length, taken: 0 };
    var steps: LineStep<I>[] = images.map(function (image) {
      return { image: image, send: send };
    });
    this.append(steps.concat({ send: send }));
  }

  /* Something that may let the line go on: output was parsed, a size applied, the terminal
     ready. */
  changed(): void {
    this.look();
  }

  /* The terminal disconnected, is sent its screen anew or changed its size. The line goes on, but
     what it read before counts for nothing, and with an image in the prompt it writes only once it
     has seen that the prompt still holds it. */
  interrupted(): void {
    var phase = this.phase;
    if (!phase) return;
    /* The server forgets the hold of a terminal that disconnects. */
    if (this.holding) this.page.hold();
    if (this.shown) this.interruptedSinceShown = true;
    if (phase.name === "prompt") {
      phase.previous = null;
      phase.agreed = false;
    } else if (phase.name === "label") {
      phase.readableAt = null;
    }
  }

  /* The page wrote something to the terminal that is not the line's own, typing included, but not
     what isReport() tells. A label that shows is still taken; without one the line cannot tell
     whether the image was refused. */
  wrote(): void {
    if (this.phase && this.phase.name === "label") this.phase.wrote = true;
    if (this.missed) this.missed.wrote = true;
  }

  /* The terminal closes. Ends everything without a word to the page and answers `{images, reason}`
     for PendingImages.keep(): the images whose labels have not shown, and why the first of them has
     failed, or null. It has when its path is pasted and its label still awaited: whether the
     session took it can no longer be checked. */
  drop(): { images: I[]; reason: string | null } {
    var awaitsLabel = !!this.phase && this.phase.name === "label";
    this.missed = null;
    this.progress = null;
    return {
      images: imagesOf(this.halt()),
      reason: awaitsLabel ? SENTENCES.couldNotCheck : null,
    };
  }

  /* Whether something the page writes now could come too soon for an image. */
  isBusy(): boolean {
    return this.phase !== null;
  }

  isSending(): boolean {
    return this.steps.some(function (step) {
      return !step.image;
    });
  }

  append(steps: LineStep<I>[]): void {
    if (!steps.length) return;
    this.steps = this.steps.concat(steps);
    if (!this.phase) this.next(true);
  }

  /* Starts the first step. `clear`: a message may be written at once, because the page's last write
     is known to have done its work. */
  next(clear: boolean): void {
    var step = this.steps[0];
    if (!step) {
      this.finish();
      return;
    }
    if (step.image) {
      this.findPrompt(null);
      this.sayUnderWay(stepSentence(step, null));
      this.look();
    } else if (clear) {
      this.write(step.send!);
    } else {
      var phase: LinePhase = { name: "ready", due: this.clock.now() + READY_WAIT_MS };
      this.enter(phase);
      this.look();
      if (this.phase === phase) this.sayUnderWay(SENTENCES.waiting);
    }
  }

  enter(phase: LinePhase): void {
    this.cancelUpload();
    if (phase.path) this.holding = true;
    if (this.holding) this.page.hold();
    this.phase = phase;
    this.wakeAt(phase.due);
  }

  /* Sets the line's one timer, for `due` or the end of the missed image, whichever comes first;
     without either there is none. A browser counts whole milliseconds, so its timer can be a
     fraction of one early, and nothing else may come to look again. */
  wakeAt(due?: number): void {
    if (this.timer !== null) this.clock.clearTimeout(this.timer);
    this.timer = null;
    var at = this.missed ? Math.min(this.missed.end, due ?? Infinity) : due;
    if (at === undefined) return;
    var self = this;
    this.timer = this.clock.setTimeout(
      function () {
        self.timer = null;
        if (self.clock.now() < at!) {
          self.wakeAt(due);
          return;
        }
        if (at !== due) {
          /* Woken for the missed image: not every phase arms its own time again. */
          self.endWatch();
          self.wakeAt(due);
        }
        self.look();
      },
      Math.max(0, at - this.clock.now()),
    );
  }

  /* Gives up the missed image once its time is over. */
  endWatch(): void {
    var missed = this.missed;
    if (!missed || this.clock.now() < missed.end) return;
    this.missed = null;
    if (!missed.send) return;
    this.page.replaceStatus(missed.said, stoppedSentence(missed.send, SENTENCES.stillNotConfirmed));
  }

  sayUnderWay(sentence: string): void {
    if (sentence === this.progress) return;
    this.progress = sentence;
    this.page.status(sentence, true);
  }

  /* Reads the screen, if it can be read, and only then judges the phase's time: a timer of a page
     asleep in the background fires late, with the label there. The end of a missed image is judged
     first, so that a page that slept past it sends nothing. */
  look(): void {
    this.endWatch();
    /* The page asks at every output, and finding its readiness can mean measuring its layout. */
    if (!this.phase && !this.missed) return;
    var readiness = this.page.readiness();
    var readable = readiness === "ready" || readiness === "noPaste";
    if (readable && this.findMissedLabel()) return;
    var phase = this.phase;
    if (!phase) return;
    if (phase.name === "ready") {
      if (readable) this.write(this.steps[0].send!);
      else if (this.clock.now() >= phase.due) this.stop(noSteadyScreen(readiness));
    } else if (phase.name === "prompt") {
      this.lookForPrompt(phase, readiness);
    } else if (phase.name === "upload") {
      if (this.clock.now() >= phase.due) this.stop(SENTENCES.uploadTooSlow);
    } else if (phase.name === "label") {
      this.lookForLabel(phase, readable);
    } else if (phase.name === "settling") {
      this.lookAgain(phase, readable);
    }
  }

  /* Looks for the prompt to upload the step's image for or, with its `path`, to paste that into. */
  findPrompt(path: string | null): void {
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
  }

  /* Goes on at once when two readings in a row agree on a prompt. Whatever else the screen shows
     may still change, so only what it shows at the limit says why the line stops. */
  lookForPrompt(phase: PromptPhase, readiness: Readiness): void {
    if (readiness === "noPaste") {
      this.stop(SENTENCES.noPaste);
      return;
    }
    var now = this.clock.now();
    var readable = readiness === "ready";
    if (readable && (!phase.previous || now >= phase.readAt! + READING_GAP_MS)) {
      var reading = this.page.read();
      phase.agreed = !!phase.previous && sameReading(phase.previous, reading);
      phase.previous = reading;
      phase.readAt = now;
      if (phase.agreed) this.makeRoomFor(reading);
      if (phase.agreed && takesImage(reading) && this.stillHolds(reading)) {
        this.sayUnderWay(stepSentence(this.steps[0], phase.path));
        if (phase.path) this.paste(phase.path, reading);
        else this.upload();
        return;
      }
    }
    if (now >= phase.due) {
      var outOfSight = phase.previous && promptOutOfSight(phase.previous);
      if (!readable || !phase.agreed) this.stop(noSteadyScreen(readiness));
      else if (outOfSight) this.stop(outOfSight.beforePaste);
      else if (this.stillHolds(phase.previous!)) this.stop(SENTENCES.noPrompt);
      else this.stop(SENTENCES.promptChanged);
      return;
    }
    var wakeAt = phase.due;
    if (now >= phase.sayAt) this.sayUnderWay(SENTENCES.looking);
    else wakeAt = phase.sayAt;
    if (readable) wakeAt = Math.min(wakeAt, phase.readAt! + READING_GAP_MS);
    this.wakeAt(wakeAt);
  }

  /* A Send needs nothing more of its user, so where the screen of `reading` is too low for the
     prompt, the page is asked for the room. */
  makeRoomFor(reading: PromptReading): void {
    var send = this.steps[0].send;
    if (reading.tooLow && send && send.total && this.page.makeRoom) this.page.makeRoom();
  }

  /* Whether nothing speaks against the line's images still being in the prompt of `reading`. Only
     an interruption makes the line ask. */
  stillHolds(reading: PromptReading): boolean {
    return !this.interruptedSinceShown || labelHolds(this.shown!, reading);
  }

  upload(): void {
    var self = this;
    var phase: UploadPhase = {
      name: "upload",
      due: this.clock.now() + UPLOAD_LIMIT_MS,
      cancel: null,
    };
    this.enter(phase);
    var cancel = this.page.upload(this.steps[0].image!, function (refusal, path) {
      if (self.phase !== phase) return;
      phase.cancel = null;
      if (refusal) {
        self.stop(refusal);
        return;
      }
      self.findPrompt(path!);
      self.sayUnderWay(stepSentence(self.steps[0], path!));
      self.look();
    });
    if (this.phase === phase) phase.cancel = cancel || null;
  }

  /* Leaves the phase of an upload that has not been answered, and cancels it. The phase goes first,
     because a cancelled upload may still answer. */
  cancelUpload(): void {
    var phase = this.phase;
    if (!phase || phase.name !== "upload" || !phase.cancel) return;
    this.phase = null;
    phase.cancel();
  }

  paste(path: string, before: PromptReading): void {
    var now = this.clock.now();
    this.missed = null;
    this.enter({
      name: "label",
      due: now + LABEL_LOOK_MS,
      end: now + LABEL_LIMIT_MS,
      before: before,
      /* For how long the screen could be read since the paste, and when it last could, or null when
         the next look has none to count from. */
      readableMs: 0,
      readableAt: now,
      wrote: false,
    });
    this.page.paste(path);
  }

  lookForLabel(phase: LabelPhase, readable: boolean): void {
    var now = this.clock.now();
    var outOfSight = null;
    if (readable) {
      var reading = this.page.read();
      outOfSight = promptOutOfSight(reading);
      this.makeRoomFor(reading);
      if (labelShown(phase.before, reading)) {
        this.labelled(this.steps[0].image!, reading);
        return;
      }
      if (phase.readableAt !== null) {
        phase.readableMs += Math.min(now - phase.readableAt, LABEL_LOOK_COUNTS_MS);
      }
    }
    phase.readableAt = readable ? now : null;
    var readLongEnough = phase.readableMs >= LABEL_WAIT_MS;
    if (readLongEnough || now >= phase.end) {
      if (outOfSight) this.endWait(phase, outOfSight.afterPaste);
      else if (readLongEnough && !phase.wrote) this.endWait(phase, SENTENCES.noLabel);
      else this.endWait(phase, SENTENCES.couldNotCheck);
    } else {
      phase.due = Math.min(
        now + LABEL_LOOK_MS,
        now + LABEL_WAIT_MS - phase.readableMs,
        phase.end,
      );
      this.wakeAt(phase.due);
    }
  }

  endWait(phase: LabelPhase, reason: string): void {
    var step = this.steps[0];
    this.missed = {
      image: step.image!,
      before: phase.before,
      send: step.send,
      steps: this.steps.filter(function (other) {
        return other.send === step.send;
      }),
      wrote: false,
      end: this.clock.now() + LABEL_LIMIT_MS,
      said: stopSentence(this.steps, reason),
    };
    this.stop(reason);
  }

  /* Whether the label of an image whose wait had ended shows after all. Its Send then goes on,
     unless something was written since or the page has something else to send by now. */
  findMissedLabel(): boolean {
    var missed = this.missed;
    if (!missed) return false;
    var reading = this.page.read();
    if (!labelShown(missed.before, reading)) return false;
    this.missed = null;
    if (this.resumes(missed)) {
      this.steps = missed.steps;
      this.sayUnderWay(SENTENCES.waiting);
      this.labelled(missed.image, reading);
    } else if (this.labelled(missed.image, reading)) {
      this.progress = null;
      this.page.status(SENTENCES.lateLabel);
    }
    return true;
  }

  resumes(missed: MissedImage<I>): boolean {
    if (this.phase || missed.wrote || !missed.send || !this.page.resume) return false;
    return this.page.resume(imagesOf(missed.steps), missed.send.text);
  }

  /* The image is in the prompt, so nothing has to send it any more. A step under way for another
     image starts anew after the pause, since the prompt has changed. */
  labelled(image: I, reading: PromptReading): unknown {
    this.steps = this.steps.filter(function (step) {
      if (!step.image || step.image.id !== image.id) return true;
      if (step.send) step.send.taken += 1;
      return false;
    });
    /* A label that shows late finds the line released, and what it writes next goes with it. */
    if (this.steps.length) this.holding = true;
    this.shown = reading;
    this.interruptedSinceShown = false;
    var due = this.clock.now() + AFTER_LABEL_MS;
    this.enter({ name: "settling", due: due, end: due + READY_WAIT_MS, repeated: false });
    return this.page.taken(image);
  }

  /* The second look, which matters only to what the line itself writes next. A redraw can make it
     fail once; after an interruption the prompt may take longer to come back. */
  lookAgain(phase: SettlingPhase, readable: boolean): void {
    var now = this.clock.now();
    if (now < phase.due) return;
    if (!this.steps.length) {
      this.finish();
      return;
    }
    var reading = readable ? this.page.read() : null;
    if (reading && labelHolds(this.shown!, reading)) {
      this.next(true);
      return;
    }
    if (reading) this.makeRoomFor(reading);
    if (now >= phase.end || (phase.repeated && reading && !this.interruptedSinceShown)) {
      var outOfSight = reading && promptOutOfSight(reading);
      this.stop(outOfSight ? outOfSight.beforePaste : SENTENCES.promptChanged);
    } else if (!reading) {
      this.wakeAt(phase.end);
    } else {
      phase.repeated = true;
      phase.due = Math.min(now + READING_GAP_MS, phase.end);
      this.wakeAt(phase.due);
    }
  }

  /* For a Send without text called only while the screen can be read. */
  write(send: LineSend): void {
    /* Typing puts the cursor back into the prompt, Enter alone acts on the list. */
    if (!send.text && this.page.read().inList) {
      this.stop(SENTENCES.inAgentList);
      return;
    }
    this.steps.shift();
    this.missed = null;
    this.forgetShown();
    var phase: LinePhase = { name: "writing" };
    this.enter(phase);
    if (send.text) this.page.sendMessage(send.text);
    else this.page.pressEnter();
    this.page.ended(true);
    if (this.phase === phase) this.next(false);
  }

  /* Ends the line's work and returns the steps that were not done. */
  halt(): LineStep<I>[] {
    var steps = this.steps;
    this.cancelUpload();
    this.steps = [];
    this.phase = null;
    this.forgetShown();
    this.wakeAt();
    if (this.holding) {
      this.holding = false;
      this.page.release();
    }
    return steps;
  }

  forgetShown(): void {
    this.shown = null;
    this.interruptedSinceShown = false;
  }

  finish(): void {
    this.halt();
    if (this.progress) {
      this.progress = null;
      this.page.status(null);
    }
    this.page.idle();
  }

  /* Stops the whole line: `reason` is one of the sentences or the server's refusal. */
  stop(reason: string): void {
    var steps = this.halt();
    var images = imagesOf(steps);
    var last = steps.find(function (step) {
      return !step.image;
    });
    this.progress = null;
    if (images.length) this.page.kept(images, reason);
    this.page.status(stopSentence(steps, reason));
    if (last) this.page.ended(false);
    this.page.idle();
  }
}

function imagesOf<I>(steps: LineStep<I>[]): I[] {
  return steps
    .filter(function (step) {
      return step.image;
    })
    .map(function (step) {
      return step.image!;
    });
}

/* What the line says while it works on the image of `step`: uploaded already when it has a `path`. */
function stepSentence<I>(step: LineStep<I>, path: string | null): string {
  if (path) return SENTENCES.waiting;
  var send = step.send;
  return send ? uploadingSentence(send.taken + 1, send.total) : SENTENCES.uploading;
}

/* Why the line stops at its limit when it found no steady screen. */
function noSteadyScreen(readiness: Readiness): string {
  return readiness === "disconnected" ? SENTENCES.notConnected : SENTENCES.unsteady;
}

/* What the status line says when the line stops for `reason` with `steps` not done. */
function stopSentence<I>(steps: LineStep<I>[], reason: string): string {
  var last = steps.find(function (step) {
    return !step.image;
  });
  if (!last) return reason;
  /* A Send that waits behind an image pasted on its own does not go out by itself. */
  if (isUnconfirmed(reason) && !steps[0].send) return reason + " " + SENTENCES.messageKept;
  return stoppedSentence(last.send!, reason);
}

/* What the status line says of a Send that stopped for `reason`. */
function stoppedSentence(send: LineSend, reason: string): string {
  if (reason === SENTENCES.promptChanged || reason === SENTENCES.inAgentList) return reason;
  if (send.taken) {
    if (send.taken === send.total) {
      if (reason === SENTENCES.questionBeforePaste) {
        return unsentMessageSentence(send, ANSWER_THEN);
      }
      if (reason === SENTENCES.tooLowBeforePaste) {
        return unsentMessageSentence(send, MAKE_ROOM_THEN);
      }
    }
    return stoppedSendSentence(send.taken, reason);
  }
  if (reason === SENTENCES.noLabel) return SENTENCES.noLabelInSend;
  if (reason === SENTENCES.questionAfterPaste) return SENTENCES.questionAfterPasteInSend;
  if (reason === SENTENCES.tooLowAfterPaste) return SENTENCES.tooLowAfterPasteInSend;
  return reason === SENTENCES.couldNotCheck ? SENTENCES.couldNotCheckInSend : reason;
}

export {
  readPrompt,
  labelShown,
  labelHolds,
  isReport,
  SENTENCES,
  uploadingSentence,
  stoppedSendSentence,
  isUnconfirmed,
  takesImage,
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
};
export type {
  ImageLimits,
  HandedKind,
  Handed,
  ImageSource,
  ImageDestination,
  Composing,
  Done,
  PendingState,
  PendingImage,
  Timer,
  Timers,
  Clock,
  TerminalKey,
  PasteAction,
  ScreenBuffer,
  PromptReading,
  Readiness,
  LinePage,
};
