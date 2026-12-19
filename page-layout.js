/* The page's layout logic: the window width at which a session's Decisions view and Control view
   are shown next to each other (the side-by-side layout), what to show for a session, and which key
   chord leaves the terminal. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.PageLayout = factory();
})(this, function () {
  "use strict";

  /* The smallest terminal the side-by-side layout gives room to. */
  var SIDE_BY_SIDE_COLUMNS = 80;

  var MEASURES = [
    "padLeft",
    "padRight",
    "column",
    "gap",
    "frameBorders",
    "cellWidth",
    "scrollbar",
  ];

  function measure(value) {
    return typeof value === "number" && isFinite(value) && value >= 0;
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
     Decisions view alone, with no empty half. */
  function views(input) {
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
    leavesTerminal: leavesTerminal,
  };
});
