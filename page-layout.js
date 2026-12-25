/* The page's layout logic: the arrangement of the page, the window width at which the sessions list,
   a session's Decisions view and its Control view are shown next to each other (the side-by-side
   layout), the width of the sessions list, the split between the two views and what the keys and
   values of the two dividers are, what to show for a session, which parts of the page surround the
   terminal, what a low screen or an open on-screen keyboard leaves of them, how high the terminal's
   frame and the message box are, where the wheel goes over the tab strip and the start form, and
   which key chord leaves the terminal. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.PageLayout = factory();
})(this, function () {
  "use strict";

  /* The smallest terminal the side-by-side layout gives room to. */
  var SIDE_BY_SIDE_COLUMNS = 80;

  /* The narrowest the divider makes the Decisions half, in CSS pixels. */
  var DECISIONS_MIN_WIDTH = 400;

  /* The sessions list's width without a stored one, and its limits, in CSS pixels. */
  var SESSIONS_WIDTH = 248;
  var SESSIONS_MIN_WIDTH = 184;
  var SESSIONS_MAX_WIDTH = 360;

  /* The widest window, in CSS pixels, that is arranged as a phone whatever the pointer. */
  var PHONE_MAX_WIDTH = 700;

  /* How far one arrow key moves a divider, in CSS pixels, without and with Shift. */
  var DIVIDER_STEP = 16;
  var DIVIDER_LARGE_STEP = 80;

  /* A split as it is stored: a decimal number with no sign, exponent or surrounding text. */
  var PLAIN_DECIMAL = /^(\d+(\.\d+)?|\.\d+)$/;

  var WHOLE_NUMBER = /^\d+$/;

  /* How far, in CSS pixels, the visible viewport must be below the tallest one seen at the current
     window width for the on-screen keyboard to count as open: a keyboard is far taller, a browser's
     collapsing address bar is not. */
  var KEYBOARD_MIN_HEIGHT = 120;

  /* The visible viewport's height, in CSS pixels, below which the message box and the key row do not
     both fit in it: a small phone held sideways leaves less than one row of buttons above its
     keyboard. */
  var SQUEEZED_HEIGHT = 120;

  /* The visible viewport's height, in CSS pixels, that the compact bar, the message box, the key row
     and five rows of the terminal need together above an open on-screen keyboard. */
  var LOW_WITH_KEYBOARD_HEIGHT = 220;

  /* The greatest height, in CSS pixels, of a screen that counts as short. */
  var SHORT_SCREEN_HEIGHT = 480;

  /* How long, in milliseconds, the window's width and the visible viewport's height must stay the same
     to count as settled. It is shorter than the settleMs of terminal-size.js, so that a bar that
     comes back when the keyboard is found closed restarts that wait, and the session is resized once
     and not twice. */
  var KEYBOARD_SETTLE_MS = 150;

  /* Scroll positions are fractional, so a box this close to an end is at that end. */
  var SCROLL_END_SLACK = 1;

  /* What surrounds the sessions list and the main view at any width, and what the side-by-side
     layout needs besides. */
  var EDGE_MEASURES = ["padLeft", "padRight", "scrollbar", "handle"];
  var SIDE_BY_SIDE_MEASURES = EDGE_MEASURES.concat([
    "gap",
    "frameBorders",
    "cellWidth",
  ]);

  function finite(value) {
    return typeof value === "number" && isFinite(value);
  }

  function measure(value) {
    return finite(value) && value >= 0;
  }

  function hasMeasures(measures, names) {
    return (
      !!measures &&
      names.every(function (name) {
        return measure(measures[name]);
      })
    );
  }

  function clampWidth(width, limits) {
    return Math.min(Math.max(Math.round(width), limits.min), limits.max);
  }

  /* The width, borders included, of the smallest terminal frame the side-by-side layout gives room
     to. */
  function terminalMinWidth(measures) {
    return (
      measures.frameBorders +
      Math.round(SIDE_BY_SIDE_COLUMNS * measures.cellWidth)
    );
  }

  /* The smallest window width, in CSS pixels, at which the side-by-side layout is used: the narrowest
     sessions list, its handle, the narrowest Decisions view, the divider (`gap`) and a terminal frame
     whose room fits SIDE_BY_SIDE_COLUMNS columns. It depends neither on the width the list has nor on
     the split. `cellWidth` is the unrounded width of one terminal cell, and the terminal draws
     Math.round(cols * cellWidth) pixels. `scrollbar` is the width a scrollbar of the document takes.
     Side by side the document does not scroll, so the caller gives 0. */
  function sideBySideWidth(measures) {
    if (!hasMeasures(measures, SIDE_BY_SIDE_MEASURES)) return null;
    if (!(measures.cellWidth > 0)) return null;
    return (
      measures.padLeft +
      SESSIONS_MIN_WIDTH +
      measures.handle +
      DECISIONS_MIN_WIDTH +
      measures.gap +
      terminalMinWidth(measures) +
      measures.padRight +
      measures.scrollbar
    );
  }

  /* The sessions list's width that a stored text holds, or null. */
  function readSessionsWidth(text) {
    if (typeof text !== "string" || !WHOLE_NUMBER.test(text)) return null;
    var width = Number(text);
    return Number.isSafeInteger(width) ? width : null;
  }

  function sessionsText(width) {
    return String(Math.round(width));
  }

  /* The limits of the sessions list's width and its width without a stored one, or null when they
     cannot be worked out. `max` leaves what stands beside the list its least width: the Decisions
     view and the terminal in a window wide enough for both, one view of DECISIONS_MIN_WIDTH
     otherwise. `measures` is what sideBySideWidth() takes; without the measures of the terminal the
     window counts as not wide enough. */
  function sessionsRoom(measures, windowWidth) {
    if (!hasMeasures(measures, EDGE_MEASURES) || !finite(windowWidth)) {
      return null;
    }
    var needed = sideBySideWidth(measures);
    var beside = DECISIONS_MIN_WIDTH;
    if (needed !== null && windowWidth >= needed) {
      beside += measures.gap + terminalMinWidth(measures);
    }
    var left =
      windowWidth -
      measures.scrollbar -
      measures.padLeft -
      measures.padRight -
      measures.handle -
      beside;
    var max = Math.max(
      SESSIONS_MIN_WIDTH,
      Math.min(SESSIONS_MAX_WIDTH, Math.floor(left)),
    );
    return {
      min: SESSIONS_MIN_WIDTH,
      max: max,
      standard: Math.min(SESSIONS_WIDTH, max),
    };
  }

  /* The sessions list's width for `stored`, which may be null. As with the split, the limits hold the
     width only and what is stored stays. */
  function sessionsWidth(stored, room) {
    return stored === null ? room.standard : clampWidth(stored, room);
  }

  /* What a key pressed on the sessions list's divider does, as resizeKey() says it. */
  function sessionsKey(event, width, room) {
    return resizeKey(event, width, room);
  }

  /* What the sessions list's divider tells assistive technology, in CSS pixels. */
  function sessionsValues(width, room) {
    return {
      now: width,
      min: room.min,
      max: room.max,
      text: "Sessions list " + width + " pixels",
    };
  }

  /* The room the two halves have side by side, or null when it cannot be worked out. `measures` is
     what sideBySideWidth() takes, with `sessions`, the width the sessions list is shown at, and
     `column`, the Decisions half's default width. `span` is the width of the two halves together,
     `min` and `max` are the limits of the Decisions half, and `standard` is its width without a
     split. */
  function halves(measures, windowWidth) {
    if (
      sideBySideWidth(measures) === null ||
      !hasMeasures(measures, ["sessions", "column"]) ||
      !finite(windowWidth)
    ) {
      return null;
    }
    var span =
      windowWidth -
      measures.scrollbar -
      measures.padLeft -
      measures.padRight -
      measures.sessions -
      measures.handle -
      measures.gap;
    var limits = {
      min: DECISIONS_MIN_WIDTH,
      max: span - terminalMinWidth(measures),
    };
    return {
      span: span,
      min: limits.min,
      max: limits.max,
      standard: clampWidth(measures.column, limits),
    };
  }

  /* The split, the Decisions half's share of `span`, that a stored text holds, or null. */
  function readSplit(text) {
    if (typeof text !== "string" || !PLAIN_DECIMAL.test(text)) return null;
    var split = Number(text);
    return split > 0 && split < 1 ? split : null;
  }

  /* The text to store for a Decisions half `width` pixels wide. Four digits give every whole width
     back exactly in any window narrower than 10000 pixels. */
  function splitText(width, halves) {
    return (width / halves.span).toFixed(4);
  }

  function clampDecisions(width, halves) {
    return clampWidth(width, halves);
  }

  /* The Decisions half's width under `split`, which may be null. The limits hold the width only: the
     split itself stays, and gives its own width again in a window with room for it. */
  function decisionsWidth(split, halves) {
    if (split === null) return halves.standard;
    return clampDecisions(split * halves.span, halves);
  }

  /* What a key pressed on a divider does to the part before it, `width` pixels wide: `{ width: w }`,
     `{ reset: true }` for going back to the default width, or null when the key is not the
     divider's. */
  function resizeKey(event, width, limits) {
    if (event.ctrlKey || event.altKey || event.metaKey) return null;
    var step = event.shiftKey ? DIVIDER_LARGE_STEP : DIVIDER_STEP;
    switch (event.key) {
      case "ArrowLeft":
        return { width: clampWidth(width - step, limits) };
      case "ArrowRight":
        return { width: clampWidth(width + step, limits) };
      case "Home":
        return { width: limits.min };
      case "End":
        return { width: limits.max };
      case "Enter":
        return { reset: true };
      default:
        return null;
    }
  }

  /* What a key pressed on the divider between the halves does to a Decisions half `width` pixels
     wide, as resizeKey() says it. */
  function dividerKey(event, width, halves) {
    return resizeKey(event, width, halves);
  }

  /* What the divider tells assistive technology: its value and limits as whole percentages of `span`,
     and a text that also names the terminal's `columns` unless they are null. */
  function separatorValues(width, halves, columns) {
    function percent(pixels) {
      return Math.round((pixels / halves.span) * 100);
    }
    var now = percent(width);
    var text = "Decisions " + now + "%";
    if (columns !== null) text += ", terminal " + columns + " columns";
    return {
      now: now,
      min: percent(halves.min),
      max: percent(halves.max),
      text: text,
    };
  }

  /* `needed` is sideBySideWidth(), or null when it could not be worked out. */
  function wide(input) {
    return (
      input.finePointer === true &&
      typeof input.needed === "number" &&
      input.windowWidth >= input.needed
    );
  }

  /* How the page is arranged: "desk", the sessions list and both views side by side; "narrow", the
     list at the side and one view at a time; "phone", one thing at a time. */
  function arrangement(input) {
    if (wide(input)) return "desk";
    return input.finePointer === true && input.windowWidth > PHONE_MAX_WIDTH
      ? "narrow"
      : "phone";
  }

  /* Whether a stored text says that the user has closed the Control view of the side-by-side
     layout. */
  function readTerminalClosed(text) {
    return text === "closed";
  }

  /* What to show for the selected, readable session. `view` is the view the address or the remembered
     view names. Side by side every session has its Decisions view, and beside it the Control view or,
     with `terminalClosed`, the `rail` that opens it again; one view at a time, `terminalClosed` has
     no effect. A starting session (`starting`) has only the Control view, with no switcher, at every
     width and whatever is closed. */
  function views(input) {
    if (input.starting) {
      return { decisions: false, control: true, rail: false, switcher: false };
    }
    if (input.wide) {
      var closed = input.terminalClosed === true;
      return {
        decisions: true,
        control: !closed,
        rail: closed,
        switcher: false,
      };
    }
    var control = input.view === "control";
    return {
      decisions: !control,
      control: control,
      rail: false,
      switcher: true,
    };
  }

  /* Whether the on-screen keyboard is open: only without a fine pointer, while a text field has the
     focus, and when the visible viewport is more than KEYBOARD_MIN_HEIGHT below `tallestHeight`, the
     tallest it has been at the current window width. */
  function keyboardOpen(input) {
    return (
      input.finePointer !== true &&
      input.textFocused === true &&
      finite(input.visibleHeight) &&
      finite(input.tallestHeight) &&
      input.tallestHeight - input.visibleHeight > KEYBOARD_MIN_HEIGHT
    );
  }

  function withHeight(heights, width, height) {
    var changed = Object.assign({}, heights);
    changed[width] = height;
    return changed;
  }

  function withoutHeight(heights, width) {
    var changed = Object.assign({}, heights);
    delete changed[width];
    return changed;
  }

  /* Whether the visible viewport is as low as with the keyboard open, going by the heights `state`
     has for the window width. */
  function openByHeights(state, input) {
    var tallest = state.tallest[input.width];
    if (finite(tallest)) {
      return keyboardOpen({
        finePointer: input.finePointer,
        textFocused: input.textFocused,
        visibleHeight: input.visibleHeight,
        tallestHeight: tallest,
      });
    }
    var lowest = state.lowest[input.width];
    return (
      finite(lowest) &&
      finite(input.visibleHeight) &&
      input.visibleHeight - lowest <= KEYBOARD_MIN_HEIGHT
    );
  }

  /* Whether the on-screen keyboard is open, concluded from the heights of the visible viewport, as a
     phone has no event for it. `previous` is the state this returned last, or null at the start, and
     is not changed; `input` is {finePointer, textFocused, width, visibleHeight, settled}, `settled`
     being that neither the window's width nor the visible viewport's height has changed for
     KEYBOARD_SETTLE_MS.
     In the state, `open` is the answer, and `settledOpen` and `width` are the answer and the window
     width at the last settled moment. `tallest` has, by window width, the tallest height with the
     keyboard closed, and `lowest` the lowest with it open, for a width seen only that way.
     While a phone turns, the width and the height arrive separately and in either order, so a passing
     height may belong to the other orientation: heights are recorded only when settled, and until
     then a new width keeps the last settled answer. */
  function nextKeyboard(previous, input) {
    var before = previous || {
      open: false,
      settledOpen: false,
      width: null,
      tallest: {},
      lowest: {},
    };
    var focused = input.finePointer !== true && input.textFocused === true;
    if (input.settled !== true) return movingKeyboard(before, input, focused);
    return settledKeyboard(before, input, focused);
  }

  function movingKeyboard(before, input, focused) {
    var open = false;
    if (focused) {
      open =
        input.width === before.width
          ? before.open || openByHeights(before, input)
          : before.settledOpen;
    }
    return {
      open: open,
      settledOpen: focused && before.settledOpen,
      width: before.width,
      tallest: before.tallest,
      lowest: before.lowest,
    };
  }

  function settledKeyboard(before, input, focused) {
    var width = input.width;
    var height = input.visibleHeight;
    var tallestKnown = finite(before.tallest[width]);
    var lowestKnown = finite(before.lowest[width]);
    /* Without the focus this is still true at a width with only a lowest height while the keyboard
       slides away. */
    var low =
      tallestKnown || lowestKnown
        ? openByHeights(before, input)
        : focused && before.settledOpen;
    var tallest = before.tallest;
    var lowest = before.lowest;
    if (input.finePointer !== true && finite(width) && finite(height)) {
      if (!low) {
        tallest = withHeight(
          tallest,
          width,
          tallestKnown ? Math.max(tallest[width], height) : height,
        );
        lowest = withoutHeight(lowest, width);
      } else if (focused && !tallestKnown) {
        lowest = withHeight(
          lowest,
          width,
          lowestKnown ? Math.min(lowest[width], height) : height,
        );
      }
    }
    var open = focused && low;
    return {
      open: open,
      settledOpen: open,
      width: width,
      tallest: tallest,
      lowest: lowest,
    };
  }

  /* Whether the on-screen keyboard leaves so little that only the part being typed in fits. */
  function squeezed(input) {
    return (
      input.keyboardOpen === true &&
      finite(input.visibleHeight) &&
      input.visibleHeight < SQUEEZED_HEIGHT
    );
  }

  /* Whether the on-screen keyboard leaves too little for the compact bar beside the inputs and the
     terminal. */
  function lowWithKeyboard(input) {
    return (
      input.keyboardOpen === true &&
      finite(input.visibleHeight) &&
      input.visibleHeight < LOW_WITH_KEYBOARD_HEIGHT
    );
  }

  /* Whether the screen itself is short. What an open on-screen keyboard takes does not make it so. */
  function shortScreen(input) {
    return (
      input.keyboardOpen !== true &&
      finite(input.visibleHeight) &&
      input.visibleHeight <= SHORT_SCREEN_HEIGHT
    );
  }

  /* Which parts of the page show with a session on screen. With a fine pointer the tab strip is
     always there, there is no key row and the message box is one line that grows while focused or
     holding text; side by side the header stays full, below that width the Control view has a
     one-line header and the Decisions view the full one and no message box. Without a fine pointer
     the Decisions view is unchanged, and the Control view drops the tab strip and the header for a
     compact bar, a key row and a message box. All of them stay while the on-screen keyboard is open,
     unless it leaves little: with `low` (lowWithKeyboard()) the bar goes, and with `messageFocused`
     the key row too; with `squeezed` the part being typed in is all there is, which is the message
     box with `messageFocused` and the terminal otherwise.
     `start` says where the button that starts a new session goes: "bar", its own row above the
     tab strip; "tabs", the end of the tab strip, so that it costs the terminal no row; "none",
     nowhere. Where the tabs are a list at the side, the page puts "tabs" in the bar too. With a
     fine pointer it is in the strip while a terminal is on screen (`terminal`: side
     by side with a live session, or the Control view of one) and in the bar otherwise, whatever the
     window width; without one the Decisions view has the bar and the compact Control view no
     button.
     `frame` says whether the terminal's frame shows.
     `form` says how the start form opens: "over" the page, taking no room from anything, with a fine
     pointer and a terminal on screen; "none" in the compact Control view, which has no button;
     "block", a part of the page, otherwise.
     A starting session (`starting`) has the parts of the Control view at that width and pointer,
     without the message box; without a fine pointer it keeps the tab strip while the on-screen
     keyboard is closed, so that another session is in reach. */
  function controlParts(input) {
    if (input.starting) {
      var parts = controlParts(
        Object.assign({}, input, {
          starting: false,
          view: "control",
          messageFocused: false,
        }),
      );
      parts.messageBox = false;
      if (!input.finePointer) parts.tabs = !input.keyboardOpen;
      return parts;
    }
    if (input.finePointer) {
      var control = input.view === "control";
      return {
        tabs: true,
        header: input.wide || !control ? "full" : "line",
        bar: false,
        frame: true,
        keyRow: false,
        messageBox: input.wide || control,
        messageGrows: "focus-or-text",
        start: input.terminal ? "tabs" : "bar",
        form: input.terminal ? "over" : "block",
      };
    }
    if (input.view === "decisions") {
      return {
        tabs: true,
        header: "full",
        bar: false,
        frame: true,
        keyRow: false,
        messageBox: false,
        messageGrows: "focus",
        start: "bar",
        form: "block",
      };
    }
    var squeezedOut = input.keyboardOpen && input.squeezed === true;
    var low = squeezedOut || (input.keyboardOpen && input.low === true);
    return {
      tabs: false,
      header: "none",
      bar: !low,
      frame: !(squeezedOut && input.messageFocused),
      keyRow: !squeezedOut && !(low && input.messageFocused),
      messageBox: !squeezedOut || input.messageFocused === true,
      messageGrows: "focus",
      start: "none",
      form: "none",
    };
  }

  /* Where the terminal stands, as the measures of TerminalSize.room() that depend on the layout:
     {viewportTop, viewportHeight, frameTop, below}. `input` holds, in CSS pixels, `visibleHeight`,
     the visible viewport's height; `scrollY`, how far what holds the Control view is scrolled; the boxes of the Control view (`view`) and of the
     terminal's frame (`frame`) as getBoundingClientRect() gives them; `inputsHeight`, the height of
     the message box and the key row together; `contentBottom`, the bottom of what the Control view
     holds, and `bottomGap`, the gap kept under that.
     The compact view fills the visible viewport, so its own box says where that is. The offset the
     browser reports for the viewport does not: with the keyboard open, Safari on iOS moves the
     visible viewport down the page and counts every box from there, so the offset would be counted
     twice. All that stands under the frame there is the inputs.
     Otherwise it is the frame's place in what holds the Control view, however far that is
     scrolled. */
  function terminalPlace(input) {
    if (input.compact) {
      return {
        viewportTop: input.view.top,
        viewportHeight: input.view.height,
        frameTop: input.frame.top,
        below: input.inputsHeight,
      };
    }
    return {
      viewportTop: 0,
      viewportHeight: input.visibleHeight,
      frameTop: input.frame.top + input.scrollY,
      below: input.contentBottom - input.frame.bottom + input.bottomGap,
    };
  }

  /* The terminal's frame and the part of the terminal it shows. All heights are in CSS pixels on
     screen, after scaling: `room` is what the frame may take, `drawn` the height of the whole
     terminal and `cursorBottom` the lower edge of the cursor's row, from the terminal's top. `shift`
     is how far the terminal is moved up in a frame lower than itself, so that the cursor's row is
     the last one shown, but never past either end of the terminal. */
  function terminalFrame(input) {
    var height = Math.min(Math.ceil(input.drawn), input.room);
    var hidden = Math.max(0, input.drawn - height);
    return {
      height: height,
      shift: Math.min(Math.max(0, input.cursorBottom - height), hidden),
    };
  }

  /* The height of the message box's text field: `wanted`, what its text needs, as far as the
     terminal keeps the height `rows`, and never less than `line`, one line. `room` is the terminal's
     room and `taken` the height of the message box row. Both must be measured in the same state:
     what one gains the other loses, so their sum, and with it the result, does not depend on the
     height the field had when they were measured. */
  function messageBoxHeight(input) {
    var most = input.room + input.taken - input.rows;
    return Math.max(input.line, Math.min(input.wanted, most));
  }

  /* Where the row of pending images goes. "none": no row is shown. "room": it stands above the
     inputs and takes its height from the terminal. "over": it lies over the terminal's lower edge
     and takes none, in a compact view whose visible viewport holds no row besides what is there.
     `previous` is what this returned last, or null; `input` is {images, held, compact, width,
     height, above, inputs, row}: the count of images, the visible viewport's size, and the heights
     of what stands above the inputs (a terminal without any rows included), of the inputs without
     the row, and of the row with its gap. While `held`, the room the row takes changes only with the
     viewport: a row that took some stays, though empty, and one that took none goes over. */
  function pendingRow(previous, input) {
    var holding = input.held && !!previous;
    var keeps = holding && previous.place === "room";
    var sameViewport =
      holding && previous.width === input.width && previous.height === input.height;
    var place;
    if (!input.images && !keeps) place = "none";
    else if (sameViewport) place = keeps ? "room" : "over";
    else if (input.compact && input.above + input.inputs + input.row > input.height) place = "over";
    else place = "room";
    return { place: place, width: input.width, height: input.height };
  }

  /* What a wheel over the tab strip does. "leave": the browser handles it, as zoom (Ctrl or Meta
     held) or as a sideways scroll. "turn": scroll the strip sideways and stop the default, at its end
     too. "stop": the strip does not overflow, so stop the default and do nothing. The page never
     scrolls from a wheel over the strip. */
  function stripWheel(input) {
    if (
      input.ctrlKey ||
      input.metaKey ||
      Math.abs(input.deltaY) <= Math.abs(input.deltaX)
    ) {
      return "leave";
    }
    return input.overflows ? "turn" : "stop";
  }

  /* Whether one of the scrollable boxes, each with its scrollTop, clientHeight and scrollHeight, can
     still scroll the way `deltaY` points. */
  function scrollsWithin(boxes, deltaY) {
    if (!deltaY) return false;
    return boxes.some(function (box) {
      var remaining =
        deltaY < 0
          ? box.scrollTop
          : box.scrollHeight - box.clientHeight - box.scrollTop;
      return remaining > SCROLL_END_SLACK;
    });
  }

  /* The chord that moves the focus out of the terminal. It reads the physical key, so the keyboard
     layout does not matter. */
  function leavesTerminal(event) {
    return (
      !!event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.shiftKey &&
      event.code === "Backquote"
    );
  }

  /* The rows of a list that are out of sight below `edge`, the lower edge of what is seen of it,
     and how many of those wait for the user. A row counts once more than half of it is below. */
  function belowEdge(rows, edge) {
    var below = rows.filter(function (row) {
      return (row.top + row.bottom) / 2 > edge;
    });
    return {
      rows: below.length,
      waiting: below.filter(function (row) {
        return row.waiting;
      }).length,
    };
  }

  return {
    SIDE_BY_SIDE_COLUMNS: SIDE_BY_SIDE_COLUMNS,
    sideBySideWidth: sideBySideWidth,
    SESSIONS_WIDTH: SESSIONS_WIDTH,
    SESSIONS_MIN_WIDTH: SESSIONS_MIN_WIDTH,
    SESSIONS_MAX_WIDTH: SESSIONS_MAX_WIDTH,
    readSessionsWidth: readSessionsWidth,
    sessionsText: sessionsText,
    sessionsRoom: sessionsRoom,
    sessionsWidth: sessionsWidth,
    sessionsKey: sessionsKey,
    sessionsValues: sessionsValues,
    halves: halves,
    readSplit: readSplit,
    splitText: splitText,
    decisionsWidth: decisionsWidth,
    clampDecisions: clampDecisions,
    dividerKey: dividerKey,
    separatorValues: separatorValues,
    wide: wide,
    arrangement: arrangement,
    readTerminalClosed: readTerminalClosed,
    views: views,
    KEYBOARD_MIN_HEIGHT: KEYBOARD_MIN_HEIGHT,
    KEYBOARD_SETTLE_MS: KEYBOARD_SETTLE_MS,
    keyboardOpen: keyboardOpen,
    nextKeyboard: nextKeyboard,
    SQUEEZED_HEIGHT: SQUEEZED_HEIGHT,
    squeezed: squeezed,
    LOW_WITH_KEYBOARD_HEIGHT: LOW_WITH_KEYBOARD_HEIGHT,
    lowWithKeyboard: lowWithKeyboard,
    SHORT_SCREEN_HEIGHT: SHORT_SCREEN_HEIGHT,
    shortScreen: shortScreen,
    controlParts: controlParts,
    terminalPlace: terminalPlace,
    terminalFrame: terminalFrame,
    messageBoxHeight: messageBoxHeight,
    pendingRow: pendingRow,
    stripWheel: stripWheel,
    belowEdge: belowEdge,
    scrollsWithin: scrollsWithin,
    leavesTerminal: leavesTerminal,
  };
});
