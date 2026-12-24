/* The initiative section: the plan of the initiative a session works on, read by the server from the
   planning files. Its rules are in `initiative-section.js`; this is how they fill a custom view. */
(function (root, factory) {
  if (typeof module === "object" && module.exports)
    module.exports = factory(
      require("../views.js"),
      require("../initiative-section.js"),
    );
  else root.Views.register(factory(root.Views, root.InitiativeSection));
})(this, function (Views, InitiativeSection) {
  "use strict";

  var STEP_TONE = {
    done: "ok",
    running: "accent",
    waiting: "warn",
    warn: "warn",
  };

  function summary(session) {
    if (!InitiativeSection.isSummary(session.initiative)) return null;
    return { initiative: session.initiative, items: session.items };
  }

  /* A plan of another slug is that of a directory the session named before. */
  function planOf(summary, detail) {
    return InitiativeSection.isPlan(detail) &&
      detail.slug === summary.initiative.slug
      ? detail
      : null;
  }

  function model(summary, detail, folds) {
    var line = InitiativeSection.lineOf(summary.initiative);
    var plan = planOf(summary, detail);
    return {
      title: line.slug,
      count: line.phases,
      empty: "No phases in the plan",
      notes: notesOf(line, plan),
      rows: InitiativeSection.rows(plan, folds, summary.items).map(function (
        row,
      ) {
        return Object.assign({}, row, { rowMark: Views.rowMark(row) });
      }),
    };
  }

  function notesOf(line, plan) {
    var problem = line.problem;
    var leftOut = plan && InitiativeSection.leftOutText(plan.leftOut);
    return [
      line.current && currentNote(line.current),
      line.more,
      problem && { text: problem.reason, tone: "warn", since: problem.since },
      problem &&
        problem.readAt && {
          text: "shows the reading of",
          tone: "warn",
          since: problem.readAt,
        },
      leftOut && { text: leftOut, tone: "warn" },
    ].filter(Boolean);
  }

  function currentNote(current) {
    return {
      text: current.text + (current.changed ? ", files last changed" : ""),
      tone: current.tone,
      since: current.changed,
    };
  }

  function draw(row, tools) {
    if (row.kind === "loading")
      return tools.row(
        {},
        tools.element("span", { class: "empty", text: row.text }),
      );
    if (row.kind === "completed")
      return tools.row(foldOf(row), title(row.label, tools));
    if (row.kind === "phase")
      return tools.row(
        foldOf(row),
        title(titled(row.label, row.title), tools),
        phaseFacts(row, tools),
      );
    return tools.row(
      { nested: true },
      title(titled("Task " + row.id, row.title), tools),
      taskFacts(row, tools),
    );
  }

  function foldOf(row) {
    return { foldable: row.foldable, open: row.open };
  }

  function titled(label, title) {
    return label + (title ? ": " + title : "");
  }

  function title(text, tools) {
    return tools.element("span", { class: "title", text: text });
  }

  function hint(text, tools) {
    return text ? tools.element("span", { class: "hint", text: text }) : null;
  }

  /* A hint that ends in a time. */
  function timed(text, time, tools) {
    return time
      ? tools.element(
          "span",
          { class: "hint", text: text + " " },
          tools.time(time),
        )
      : null;
  }

  function phaseFacts(row, tools) {
    return [
      stepChip(row.mark, tools),
      hint(row.tasks, tools),
      row.pr ? pullRequest(row.pr, tools) : null,
      row.branch
        ? tools.element("span", { class: "ref", text: row.branch })
        : null,
      row.commit ? reference(row.commit, tools) : null,
      hint(row.leftOut, tools),
      row.problem
        ? tools.element("span", { class: "hint warn", text: row.problem })
        : null,
      timed("first seen", row.problemSince, tools),
      timed("shows the reading of", row.readAt, tools),
      timed("files last changed", row.changed, tools),
    ];
  }

  function taskFacts(row, tools) {
    var about = [row.type, row.model, row.outcome, row.decision];
    return [
      stepChip(row.mark, tools),
      hint(about.filter(Boolean).join(", "), tools),
    ];
  }

  function stepChip(mark, tools) {
    return tools.chip(STEP_TONE[mark.kind], mark.text, mark.sign);
  }

  function reference(target, tools) {
    return tools.element(
      "span",
      { class: "ref" },
      tools.link(target.href, target.label),
    );
  }

  function pullRequest(pr, tools) {
    return [
      reference(pr, tools),
      pr.prState
        ? tools.pullRequestChips(pr.prState, pr.checks, pr.finished)
        : null,
    ];
  }

  return {
    name: "initiative",
    folds: "session-board.initiative-folds",
    startsFolded: true,
    foldScope: function (summary) {
      return summary.initiative.slug;
    },
    summary: summary,
    detail: {
      url: function (session) {
        return "sessions/" + encodeURIComponent(session.id) + "/initiative";
      },
      stamp: function (summary) {
        return summary.initiative.stamp;
      },
    },
    model: model,
    draw: draw,
  };
});
