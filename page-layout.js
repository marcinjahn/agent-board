/* The page's layout logic: the window width at which a session's Decisions view and Control view
   are shown next to each other (the side-by-side layout), what to show for a session, which parts of
   the page surround the terminal, where the wheel goes over the tab strip and the start form, and
   which key chord leaves the terminal. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.PageLayout = factory();
})(this, function () {
  "use strict";

  /* The smallest terminal the side-by-side layout gives room to. */
  var SIDE_BY_SIDE_COLUMNS = 80;

  /* How far, in CSS pixels, the visible viewport must be below the tallest one seen at the current
     window width for the on-screen keyboard to count as open: a keyboard is far taller, a browser's
     collapsing address bar is not. */
  var KEYBOARD_MIN_HEIGHT = 120;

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
      measures.frameBorders +
      Math.round(SIDE_BY_SIDE_COLUMNS * measures.cellWidth) +
      measures.padRight +
      measures.scrollbar
    );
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

  /* Which parts of the page show with a session on screen. With a fine pointer the tab strip is
     always there, there is no key row and the message box is one line that grows while focused or
     holding text; side by side the header stays full, below that width the Control view has a
     one-line header and the Decisions view the full one and no message box. Without a fine pointer
     the Decisions view is unchanged, and the Control view drops the tab strip and the header for a
     compact bar and a key row; while the on-screen keyboard is open the bar goes and the message
     box stays only while it is the focused field.
     `start` says where the button that starts a new session goes: "bar", its own row above the
     tab strip; "tabs", the end of the tab strip, so that it costs the terminal no row; "none",
     nowhere. With a fine pointer it is in the strip while a terminal is on screen (`terminal`: side
     by side with a live session, or the Control view of one) and in the bar otherwise, whatever the
     window width; without one the Decisions view has the bar and the compact Control view no
     button.
     `form` says how the start form opens: "over" the page, taking no room from anything, with a fine
     pointer and a terminal on screen; "none" in the compact Control view, which has no button;
     "block", a part of the page, otherwise.
     A starting session (`starting`) has the parts of the Control view at that width and pointer,
     without the message box; without a fine pointer it keeps the tab strip while the on-screen
     keyboard is closed, so that another session is in reach. */
  function controlParts(input) {
    if (input.starting) {
      var parts = controlParts(
        Object.assign({}, input, { starting: false, view: "control" }),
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
        keyRow: false,
        messageBox: false,
        messageGrows: "focus",
        start: "bar",
        form: "block",
      };
    }
    return {
      tabs: false,
      header: "none",
      bar: !input.keyboardOpen,
      keyRow: true,
      messageBox: !input.keyboardOpen || input.messageFocused,
      messageGrows: "focus",
      start: "none",
      form: "none",
    };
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
    wide: wide,
    views: views,
    KEYBOARD_MIN_HEIGHT: KEYBOARD_MIN_HEIGHT,
    keyboardOpen: keyboardOpen,
    controlParts: controlParts,
    stripWheel: stripWheel,
    scrollsWithin: scrollsWithin,
    leavesTerminal: leavesTerminal,
  };
});
