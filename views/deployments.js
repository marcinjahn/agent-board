/* Deployments: the rows a deploy hub writes for the pull requests and workflow runs it takes through
   a deployment. Each row is an item of kind `deploy`; this is how they fill a custom view. */
(function (root, factory) {
  if (typeof module === "object" && module.exports)
    module.exports = factory(
      require("../views.js"),
      require("../item-rules.js"),
    );
  else root.Views.register(factory(root.Views, root.ItemRules));
})(this, function (Views, ItemRules) {
  "use strict";

  var DEPLOY_STATE = {
    requested: ["", "Requested"],
    queued: ["", "Queued"],
    merging: ["accent", "Merging"],
    deploying: ["warn", "Deploying"],
    needs_you: ["bad", "Needs you"],
    succeeded: ["ok", "Deployed"],
    failed: ["bad", "Failed"],
    cancelled: ["", "Cancelled"],
  };
  var RUN_STATE = {
    queued: ["", "Queued"],
    running: ["warn", "Running"],
    waiting_approval: ["accent", "Awaiting approval"],
    succeeded: ["ok", "Succeeded"],
    failed: ["bad", "Failed"],
    cancelled: ["", "Cancelled"],
  };
  var FINISHED_KEY = "finished";
  var ITEM_KIND = "deploy";

  function isRecord(value) {
    return !!value && typeof value === "object";
  }

  function str(value) {
    return value == null || typeof value === "object" ? "" : String(value);
  }

  function webAddress(value) {
    return typeof value === "string" && value.indexOf("https://") === 0
      ? value
      : null;
  }

  /* The tone and text of a state's chip. A state that is not known is shown as it is written. */
  function chipOf(states, state) {
    if (Object.prototype.hasOwnProperty.call(states, str(state)))
      return states[str(state)];
    return str(state) ? ["", str(state)] : null;
  }

  function isDeployed(item) {
    return item.deployState === "succeeded" || item.status === "done";
  }

  function summary(session) {
    if (!Array.isArray(session.items)) return null;
    return {
      session: session,
      items: session.items.filter(function (item) {
        return (
          isRecord(item) && item.kind === ITEM_KIND && item.status !== "dropped"
        );
      }),
    };
  }

  function runRows(runs) {
    return (Array.isArray(runs) ? runs : [])
      .filter(function (run) {
        return isRecord(run) && webAddress(run.url);
      })
      .map(function (run) {
        return {
          href: run.url,
          label: str(run.label) || "Workflow run",
          chip: chipOf(RUN_STATE, run.state),
          stage: str(run.stage),
        };
      });
  }

  /* `number` is what stands before the row: its place among the unfinished ones, or a tick. */
  function itemModel(item, number, session) {
    var row = {
      key: "item/" + str(item.id),
      itemId: item.id,
      number: number,
      gone: isDeployed(item) || item.deployState === "cancelled",
      ref: ItemRules.pullRef(item),
      href: webAddress(item.url),
      chip: chipOf(DEPLOY_STATE, item.deployState) || ["", "Unknown"],
      title: str(item.title),
      runs: runRows(item.runs),
      note: ItemRules.freeText(item.note),
      delivery: ItemRules.requestDelivery(item, session),
    };
    row.rowMark = Views.rowMark(row);
    /* What a search looks through is more than the row draws, so it is no part of the mark. */
    row.searched = ItemRules.searchText(item);
    return row;
  }

  function finishedGroup(count, folds) {
    var row = {
      key: FINISHED_KEY,
      label: count + " deployed",
      foldable: true,
      open: folds.open(FINISHED_KEY, true),
      defaultOpen: true,
    };
    row.rowMark = Views.rowMark(row);
    return row;
  }

  function model(summary, detail, folds) {
    function rowOf(item, number) {
      return itemModel(item, number, summary.session);
    }
    var unfinished = summary.items
      .filter(function (item) {
        return !isDeployed(item);
      })
      .sort(ItemRules.byOrder);
    var finished = summary.items.filter(isDeployed).sort(function (a, b) {
      return ItemRules.finishedAt(b).localeCompare(ItemRules.finishedAt(a));
    });
    var rows = unfinished.map(function (item, index) {
      return rowOf(item, index + 1);
    });
    if (finished.length) {
      var group = finishedGroup(finished.length, folds);
      rows.push(group);
      if (group.open)
        rows = rows.concat(
          finished.map(function (item) {
            return rowOf(item, "✓");
          }),
        );
    }
    return {
      title: "Deployments",
      count: unfinished.length,
      empty: "No deployments yet",
      rows: rows,
    };
  }

  /* The row that folds the finished ones has nothing to find, so a search leaves only the rows
     themselves. */
  function search(row, terms) {
    return row.searched !== undefined && ItemRules.found(row.searched, terms);
  }

  function draw(row, tools) {
    if (row.itemId === undefined)
      return tools.row(
        { foldable: row.foldable, open: row.open },
        tools.element("span", { class: "title", text: row.label }),
      );
    return tools.itemRow(
      row.itemId,
      { number: row.number, gone: row.gone, delivery: row.delivery },
      [
        tools.element(
          "div",
          { class: "row" },
          tools.element(
            "span",
            { class: "ref" },
            row.href ? tools.link(row.href, row.ref || "Open") : row.ref,
          ),
          tools.chip(row.chip[0], row.chip[1]),
        ),
        row.title
          ? tools.element("span", { class: "title", text: row.title })
          : null,
        row.runs.length ? runList(row.runs, tools) : null,
        row.note ? tools.element("p", { class: "why", text: row.note }) : null,
      ],
    );
  }

  function runList(runs, tools) {
    return tools.element(
      "ul",
      { class: "runs", "aria-label": "Workflow runs" },
      runs.map(function (run) {
        return tools.element(
          "li",
          { class: "row" },
          tools.link(run.href, run.label),
          run.chip ? tools.chip(run.chip[0], run.chip[1]) : null,
          run.stage
            ? tools.element("span", { class: "stage", text: run.stage })
            : null,
        );
      }),
    );
  }

  return {
    name: "deployments",
    label: "Deploy hub",
    itemKind: ITEM_KIND,
    takesRequests: true,
    folds: "session-board.deployments-folds",
    summary: summary,
    model: model,
    search: search,
    draw: draw,
  };
});
