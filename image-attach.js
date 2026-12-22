/* The page's rule for an image given to a session: Claude Code attaches an image whose path is
   pasted into its prompt and shows an image label, `[Image #N]`, for it. Whether it did can only be
   read from the terminal emulator's screen, and only while everything received has been parsed. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.ImageAttach = factory();
})(this, function () {
  "use strict";

  /* A label as it ends the prompt text, which holds no blanks. */
  var LABEL_AT_END = /\[Image#\d+\]$/;
  /* The mark of the lines Claude Code prints under the echo of a sent prompt. */
  var UNDER_ECHO = /^\s*⎿/;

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
  };
});
