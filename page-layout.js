/* The page's layout logic: the window width at which a session's Decisions view and Control view
   are shown next to each other (the side-by-side layout), the split between those two halves and what
   the divider's keys and values are, what to show for a session, which parts of the page surround the
   terminal, how high the terminal's frame and the message box are, where the wheel goes over the tab
   strip and the start form, and which key chord leaves the terminal. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.PageLayout = factory();
})(this, function () {
  "use strict";

  /* The smallest terminal the side-by-side layout gives room to. */
  var SIDE_BY_SIDE_COLUMNS = 80;

  /* The narrowest the divider makes the Decisions half, in CSS pixels. */
  var DECISIONS_MIN_WIDTH = 400;

  /* How far one arrow key moves the divider, in CSS pixels, without and with Shift. */
  var DIVIDER_STEP = 16;
  var DIVIDER_LARGE_STEP = 80;

  /* A split as it is stored: a decimal number with no sign, exponent or surrounding text. */
  var PLAIN_DECIMAL = /^(\d+(\.\d+)?|\.\d+)$/;

  /* How far, in CSS pixels, the visible viewport must be below the tallest one seen at the current
     window width for the on-screen keyboard to count as open: a keyboard is far taller, a browser's
     collapsing address bar is not. */
  var KEYBOARD_MIN_HEIGHT = 120;

  /* The visible viewport's height, in CSS pixels, below which the message box and the key row do not
     both fit in it: a small phone held sideways leaves less than one row of buttons above its
     keyboard. */
  var SQUEEZED_HEIGHT = 120;

  /* How long, in milliseconds, the window's width and the visible viewport's height must stay the same
     to count as settled. It is shorter than the settleMs of terminal-size.js, so that a bar that
     comes back when the keyboard is found closed restarts that wait, and the session is resized once
     and not twice. */
  var KEYBOARD_SETTLE_MS = 150;

  /* Scroll positions are fractional, so a box this close to an end is at that end. */
  var SCROLL_END_SLACK = 1;

  var MEASURES = [
    "padLeft",
    "padRight",
    "column",
    "gap",
    "frameBorders",
    "cellWidth",
    "scrollbar",
  ];

  function finite(value) {
    return typeof value === "number" && isFinite(value);
  }

  function measure(value) {
    return finite(value) && value >= 0;
  }

  /* The width, borders included, of the smallest terminal frame the side-by-side layout gives room
     to. */
  function terminalMinWidth(measures) {
    return (
      measures.frameBorders +
      Math.round(SIDE_BY_SIDE_COLUMNS * measures.cellWidth)
    );
  }

  /* The smallest window width, in CSS pixels, at which the side-by-side layout is used: the Decisions
     column, the gap, and a terminal frame whose room fits SIDE_BY_SIDE_COLUMNS columns. `cellWidth`
     is the unrounded width of one terminal cell, and the terminal draws Math.round(cols * cellWidth)
     pixels. `scrollbar` is the width of a classic vertical scrollbar (0 with overlay scrollbars). It
     is always counted, whether or not the page has one at the moment, so that a scrollbar appearing
     or disappearing never flips the layout. */
  function sideBySideWidth(measures) {
    if (!measures) return null;
    for (var i = 0; i < MEASURES.length; i++) {
      if (!measure(measures[MEASURES[i]])) return null;
    }
    if (!(measures.cellWidth > 0)) return null;
    return (
      measures.padLeft +
      measures.column +
      measures.gap +
      terminalMinWidth(measures) +
      measures.padRight +
      measures.scrollbar
    );
  }

  /* The room the two halves have side by side, or null when it cannot be worked out. `measures` is
     what sideBySideWidth() takes. `span` is the width of the two halves together, `min` and `max` are
     the limits of the Decisions half under a split, and `standard` is its width without one. */
  function halves(measures, windowWidth) {
    if (sideBySideWidth(measures) === null || !finite(windowWidth)) return null;
    var span =
      windowWidth -
      measures.scrollbar -
      measures.padLeft -
      measures.padRight -
      measures.gap;
    return {
      span: span,
      min: DECISIONS_MIN_WIDTH,
      max: span - terminalMinWidth(measures),
      standard: measures.column,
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
    return Math.min(Math.max(Math.round(width), halves.min), halves.max);
  }

  /* The Decisions half's width under `split`, which may be null. The limits hold the width only: the
     split itself stays, and gives its own width again in a window with room for it. */
  function decisionsWidth(split, halves) {
    if (split === null) return halves.standard;
    return clampDecisions(split * halves.span, halves);
  }

  /* What a key pressed on the divider does to a Decisions half `width` pixels wide: `{ width: w }`,
     `{ reset: true }` for going back to no split, or null when the key is not the divider's. */
  function dividerKey(event, width, halves) {
    if (event.ctrlKey || event.altKey || event.metaKey) return null;
    var step = event.shiftKey ? DIVIDER_LARGE_STEP : DIVIDER_STEP;
    switch (event.key) {
      case "ArrowLeft":
        return { width: clampDecisions(width - step, halves) };
      case "ArrowRight":
        return { width: clampDecisions(width + step, halves) };
      case "Home":
        return { width: halves.min };
      case "End":
        return { width: halves.max };
      case "Enter":
        return { reset: true };
      default:
        return null;
    }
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

  /* What to show for the selected, readable session. `state` is the session's control state
     ("live", "ended" or "not controllable") and `view` the view the address or the remembered view
     names. Side by side, only a live session gets the terminal half; any other session gets the
     Decisions view alone, with no empty half. A starting session (`starting`) has only the Control
     view, with no switcher, at every width. */
  function views(input) {
    if (input.starting) {
      return { decisions: false, control: true, switcher: false };
    }
    if (input.wide) {
      return {
        decisions: true,
        control: input.state === "live",
        switcher: false,
      };
    }
    var control = input.view === "control";
    return { decisions: !control, control: control, switcher: true };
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

  /* Which parts of the page show with a session on screen. With a fine pointer the tab strip is
     always there, there is no key row and the message box is one line that grows while focused or
     holding text; side by side the header stays full, below that width the Control view has a
     one-line header and the Decisions view the full one and no message box. Without a fine pointer
     the Decisions view is unchanged, and the Control view drops the tab strip and the header for a
     compact bar, a key row and a message box; while the on-screen keyboard is open only the bar
     goes, unless the view is `squeezed`: then the part being typed in is all there is, which is the
     message box with `messageFocused` and the terminal otherwise.
     `start` says where the button that starts a new session goes: "bar", its own row above the
     tab strip; "tabs", the end of the tab strip, so that it costs the terminal no row; "none",
     nowhere. With a fine pointer it is in the strip while a terminal is on screen (`terminal`: side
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
    return {
      tabs: false,
      header: "none",
      bar: !input.keyboardOpen,
      frame: !(squeezedOut && input.messageFocused),
      keyRow: !squeezedOut,
      messageBox: !squeezedOut || input.messageFocused === true,
      messageGrows: "focus",
      start: "none",
      form: "none",
    };
  }

  /* Where the terminal stands, as the measures of TerminalSize.room() that depend on the layout:
     {viewportTop, viewportHeight, frameTop, below}. `input` holds, in CSS pixels, `visibleHeight`,
     the visible viewport's height; `scrollY`; the boxes of the Control view (`view`) and of the
     terminal's frame (`frame`) as getBoundingClientRect() gives them; `inputsHeight`, the height of
     the message box and the key row together; `contentBottom`, the bottom of what the Control view
     holds, and `bottomGap`, the gap kept under that.
     The compact view fills the visible viewport, so its own box says where that is. The offset the
     browser reports for the viewport does not: with the keyboard open, Safari on iOS moves the
     visible viewport down the page and counts every box from there, so the offset would be counted
     twice. All that stands under the frame there is the inputs.
     The terminal half of the side-by-side layout is fixed to the window, so its place on screen is
     its place; otherwise it is the frame's place in the page, however far that is scrolled. */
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
      frameTop: input.sideBySide ? input.frame.top : input.frame.top + input.scrollY,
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

  return {
    SIDE_BY_SIDE_COLUMNS: SIDE_BY_SIDE_COLUMNS,
    sideBySideWidth: sideBySideWidth,
    halves: halves,
    readSplit: readSplit,
    splitText: splitText,
    decisionsWidth: decisionsWidth,
    clampDecisions: clampDecisions,
    dividerKey: dividerKey,
    separatorValues: separatorValues,
    wide: wide,
    views: views,
    KEYBOARD_MIN_HEIGHT: KEYBOARD_MIN_HEIGHT,
    KEYBOARD_SETTLE_MS: KEYBOARD_SETTLE_MS,
    keyboardOpen: keyboardOpen,
    nextKeyboard: nextKeyboard,
    SQUEEZED_HEIGHT: SQUEEZED_HEIGHT,
    squeezed: squeezed,
    controlParts: controlParts,
    terminalPlace: terminalPlace,
    terminalFrame: terminalFrame,
    messageBoxHeight: messageBoxHeight,
    pendingRow: pendingRow,
    stripWheel: stripWheel,
    scrollsWithin: scrollsWithin,
    leavesTerminal: leavesTerminal,
  };
});
