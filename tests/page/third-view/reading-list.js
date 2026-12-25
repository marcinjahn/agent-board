// A made-up custom view. The check beside this file gives it to the page in the
// browser, at views/reading-list.js, which is where its paths are relative to.
(function (root, factory) {
  if (typeof module === "object" && module.exports)
    module.exports = factory(
      require("../views.js"),
      require("../item-rules.js"),
    );
  else root.Views.register(factory(root.Views, root.ItemRules));
})(this, function (Views, ItemRules) {
  "use strict";

  var STATES = {
    reading: { tone: "accent", text: "Reading" },
    overdue: { tone: "bad", text: "Overdue" },
    returned: { tone: "ok", text: "Returned" },
  };

  function summary(session) {
    if (!Array.isArray(session.items)) return null;
    return session.items.filter(function (item) {
      return item.kind === "book" && item.status !== "dropped";
    });
  }

  function bookRow(item, number) {
    var row = {
      key: "item/" + item.id,
      itemId: item.id,
      number: number,
      gone: item.status === "done",
      title: String(item.title || ""),
      state: String(item.bookState || ""),
      url: String(item.url || ""),
      note: String(item.note || ""),
    };
    row.rowMark = Views.rowMark(row);
    row.text = [row.itemId, row.title, row.state, row.url, row.note].join("\n");
    return row;
  }

  function groupRow(count, folds) {
    var row = {
      key: "returned",
      foldable: true,
      defaultOpen: false,
      open: folds.open("returned", false),
      title: count + " returned",
    };
    row.rowMark = Views.rowMark(row);
    return row;
  }

  function model(items, detail, folds) {
    var current = items.filter(function (item) {
      return item.status !== "done";
    });
    var returned = items.filter(function (item) {
      return item.status === "done";
    });
    var rows = current.map(function (item, index) {
      return bookRow(item, index + 1);
    });
    if (returned.length) {
      var group = groupRow(returned.length, folds);
      rows.push(group);
      if (group.open)
        returned.forEach(function (item, index) {
          rows.push(bookRow(item, current.length + index + 1));
        });
    }
    return {
      title: "Reading list",
      count: current.length,
      empty: "No books on the list",
      rows: rows,
    };
  }

  function search(row, terms) {
    return !!row.itemId && ItemRules.found(row.text, terms);
  }

  function draw(row, tools) {
    if (!row.itemId)
      return tools.row(
        { foldable: true, open: row.open },
        tools.element("span", { class: "title", text: row.title }),
        null,
      );
    var state = STATES[row.state] || { tone: "", text: row.state };
    return tools.itemRow(row.itemId, { number: row.number, gone: row.gone }, [
      tools.element(
        "div",
        { class: "row" },
        tools.element("span", { class: "title", text: row.title }),
        state.text ? tools.chip(state.tone, state.text) : null,
      ),
      row.url ? tools.link(row.url, "Library entry") : null,
      row.note ? tools.element("div", { class: "why", text: row.note }) : null,
    ]);
  }

  return {
    name: "reading-list",
    label: "Library member",
    itemKind: "book",
    folds: "session-board.reading-list-folds",
    summary: summary,
    model: model,
    search: search,
    draw: draw,
  };
});
