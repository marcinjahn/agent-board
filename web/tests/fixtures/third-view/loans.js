/* A made-up view module whose rows draw another item than their own, or an item without having one,
   which builds a field by its attributes, and which has a row that is no item. */

import * as Views from "../../../src/views.ts";
/* Counts renders in the page build that has these views. */
import "../render-count.js";

function loanRow(fields) {
  const row = { number: 1, ...fields };
  row.rowMark = Views.rowMark(row);
  return row;
}

function draw(row, tools) {
  if (!row.shows)
    return tools.row(
      { foldable: false, open: false },
      tools.element("span", { class: "title", text: row.title }),
    );
  return tools.itemRow(
    row.shows,
    {
      number: "L",
      gone: false,
      delivery: { text: "Not delivered.", tone: "warn", sendAgain: true },
    },
    [
      tools.element("input", {
        class: "days",
        "aria-label": "Days",
        value: "14",
      }),
      tools.element("span", {
        class: "secret",
        hidden: "",
        translate: "no",
        text: "Hidden",
      }),
    ],
  );
}

export default {
  name: "loans",
  itemKind: "loan",
  summary: (session) => session.items.filter((item) => item.kind === "loan"),
  model: (loans) => ({
    title: "Loans",
    count: loans.length,
    empty: "No loans",
    rows: [
      loanRow({
        key: "item/card",
        itemId: "loan-card",
        number: 7,
        shows: "loan-first",
      }),
      loanRow({ key: "summary", shows: "loan-second" }),
      loanRow({ key: "due", title: "Due this week" }),
    ],
  }),
  draw,
};
