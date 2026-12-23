/* The page's rules for the initiative section: what its one line says, how the phases of a plan are
   grouped and counted, how a phase or a task is marked, which pull request item belongs to a phase,
   which parts are unfolded, and the flat list of rows below the line.

   A summary is the `initiative` field of a session, a plan the reply of
   `GET /api/sessions/<sid>/initiative`. Their texts come from files, so everything returned here is
   plain text, never markup. */
(function (root, factory) {
  if (typeof module === "object" && module.exports)
    module.exports = factory(require("./item-rules.js"));
  else root.InitiativeSection = factory(root.ItemRules);
})(this, function (ItemRules) {
  "use strict";

  /* The fold key of the section itself. A phase's and the completed group's are their rows' keys. */
  var SECTION = "section";
  var COMPLETED = "completed";
  var REMEMBERED_SLUGS = 50;

  var SIGNS = {
    done: "✓",
    running: "◐",
    waiting: "‖",
    open: "○",
    other: "•",
  };
  var GATES = { merged: " to be merged", deployed: " to be deployed" };
  var UNCOUNTED = ["reverted", "dropped"];
  var PULL_URL =
    /^https?:\/\/github\.com\/([^\/?#]+\/[^\/?#]+)\/pull\/(\d+)\/?$/;

  function isRecord(value) {
    return !!value && typeof value === "object" && !Array.isArray(value);
  }

  function isText(value) {
    return typeof value === "string";
  }

  function isAbsent(value) {
    return value === null || value === undefined;
  }

  function isOptionalText(value) {
    return isAbsent(value) || isText(value);
  }

  function isCount(value) {
    return Number.isInteger(value) && value >= 0;
  }

  function isProblem(value) {
    return (
      isAbsent(value) ||
      (isRecord(value) && isText(value.reason) && isOptionalText(value.since))
    );
  }

  function isCurrent(value) {
    return (
      isAbsent(value) ||
      (isRecord(value) &&
        isText(value.id) &&
        isOptionalText(value.title) &&
        isCount(value.done) &&
        isCount(value.total) &&
        typeof value.split === "boolean")
    );
  }

  /* Fields unknown here are let through, so that a newer server's summary still draws. */
  function isSummary(value) {
    return (
      isRecord(value) &&
      isText(value.slug) &&
      isText(value.stamp) &&
      isCount(value.total) &&
      isRecord(value.counts) &&
      Object.keys(value.counts).every(function (status) {
        return isCount(value.counts[status]);
      }) &&
      isCurrent(value.current) &&
      isCount(value.currentCount) &&
      isProblem(value.problem)
    );
  }

  /* What a phase and a task have alike. */
  function isStep(value) {
    return (
      isRecord(value) &&
      isText(value.id) &&
      isOptionalText(value.title) &&
      isOptionalText(value.status) &&
      (isAbsent(value.blockedBy) ||
        (Array.isArray(value.blockedBy) && value.blockedBy.every(isText)))
    );
  }

  function isTask(value) {
    return (
      isStep(value) &&
      [value.type, value.model, value.outcome, value.decision].every(
        isOptionalText,
      )
    );
  }

  function isPhase(value) {
    return (
      isStep(value) &&
      [value.upstreamGate, value.branch, value.prUrl, value.problem].every(
        isOptionalText,
      ) &&
      (isAbsent(value.tasks) ||
        (Array.isArray(value.tasks) && value.tasks.every(isTask)))
    );
  }

  function isPlan(value) {
    return (
      isRecord(value) &&
      isText(value.slug) &&
      isText(value.stamp) &&
      isProblem(value.problem) &&
      Array.isArray(value.phases) &&
      value.phases.every(isPhase)
    );
  }

  function counted(number, one) {
    return number + " " + one + (number === 1 ? "" : "s");
  }

  function progress(done, total, one) {
    return done + " of " + counted(total, one);
  }

  function countText(count) {
    return count.split
      ? progress(count.done, count.total, "task")
      : "not split yet";
  }

  /* The server's rule of counting: what was reverted or dropped is not part of the total, and only
     what is completed is done. */
  function countTasks(tasks) {
    if (!Array.isArray(tasks)) return { split: false, done: 0, total: 0 };
    return {
      split: true,
      done: tasks.filter(isCompleted).length,
      total: tasks.filter(function (task) {
        return UNCOUNTED.indexOf(task.status) < 0;
      }).length,
    };
  }

  /* Null where the phase's tasks could not be read, which is not the same as not split. */
  function taskCountText(phase) {
    if (isAbsent(phase.tasks) && phase.problem) return null;
    return countText(countTasks(phase.tasks));
  }

  function lineOf(summary) {
    var problem = summary.problem
      ? { reason: summary.problem.reason, since: summary.problem.since || null }
      : null;
    var empty =
      summary.total === 0 &&
      Object.keys(summary.counts).every(function (status) {
        return summary.counts[status] === 0;
      });
    var line = {
      slug: summary.slug,
      phases: null,
      current: null,
      more: null,
      problem: problem,
    };
    if (problem && empty) return line;
    line.phases = progress(
      summary.counts.completed || 0,
      summary.total,
      "phase",
    );
    var current = summary.current;
    if (!current) return line;
    line.current =
      "Phase " +
      current.id +
      (current.title ? ": " + current.title : "") +
      ", " +
      countText(current);
    if (summary.currentCount > 1)
      line.more = "and " + (summary.currentCount - 1) + " more in progress";
    return line;
  }

  function isCompleted(step) {
    return step.status === "completed";
  }

  function groups(plan) {
    var completed = plan.phases.filter(isCompleted);
    return {
      open: plan.phases.filter(function (phase) {
        return !isCompleted(phase);
      }),
      completed: completed,
      completedLabel: counted(completed.length, "completed phase"),
    };
  }

  /* The ids that every entry carrying them has completed. An id no entry has is not among them. */
  function completedIds(steps) {
    var completed = new Map();
    steps.forEach(function (step) {
      completed.set(
        step.id,
        completed.get(step.id) !== false && isCompleted(step),
      );
    });
    return new Set(
      Array.from(completed.keys()).filter(function (id) {
        return completed.get(id);
      }),
    );
  }

  function listed(ids) {
    if (ids.length < 2) return ids.join("");
    return ids.slice(0, -1).join(", ") + " and " + ids[ids.length - 1];
  }

  function mark(kind, words) {
    return { kind: kind, sign: SIGNS[kind], text: words };
  }

  function stepMark(step, done, noun, gate) {
    if (isCompleted(step)) return mark("done", "done");
    if (step.status === "in_progress") return mark("running", "in progress");
    if (step.status !== "pending") {
      return mark(
        "other",
        step.status ? step.status.replace(/_/g, " ") : "no status",
      );
    }
    var waitedFor = Array.from(new Set(step.blockedBy || [])).filter(
      function (id) {
        return !done.has(id);
      },
    );
    if (!waitedFor.length) return mark("open", "not started");
    return mark(
      "waiting",
      "waiting for " + noun + " " + listed(waitedFor) + gate,
    );
  }

  function markOfPhase(phase, done) {
    return stepMark(phase, done, "Phase", GATES[phase.upstreamGate] || "");
  }

  function markOfTask(task, done) {
    return stepMark(task, done, "Task", "");
  }

  /* `phases` are all of the plan, `tasks` all of the task's phase: the blockers are among them. */
  function phaseMark(phase, phases) {
    return markOfPhase(phase, completedIds(phases));
  }

  function taskMark(task, tasks) {
    return markOfTask(task, completedIds(tasks));
  }

  function address(url) {
    return url.replace(/\/+$/, "");
  }

  /* The session's `pr` item with the phase's address, or null. Where several have it, one that was
     not dropped. */
  function prItem(phase, items) {
    if (!phase.prUrl || !Array.isArray(items)) return null;
    var wanted = address(phase.prUrl);
    var matching = items.filter(function (item) {
      return (
        isRecord(item) &&
        item.kind === "pr" &&
        isText(item.url) &&
        address(item.url) === wanted
      );
    });
    var kept = matching.filter(function (item) {
      return item.status !== "dropped";
    });
    return kept[0] || matching[0] || null;
  }

  /* A plan's address may be `http` as well as `https`. `prState` and `checks` are as the item holds
     them, and null without an item. */
  function pullRequest(phase, items) {
    if (!phase.prUrl) return null;
    var item = prItem(phase, items);
    var parts = PULL_URL.exec(phase.prUrl);
    return {
      label: parts ? parts[1] + "#" + parts[2] : phase.prUrl,
      href: /^https?:\/\//.test(phase.prUrl) ? phase.prUrl : null,
      prState: item && isText(item.prState) ? item.prState : null,
      checks: item && isText(item.checks) ? item.checks : null,
      finished: ItemRules.isFinishedPr(item),
    };
  }

  function escaped(id) {
    return id.replace(/%/g, "%25").replace(/\//g, "%2F").replace(/#/g, "%23");
  }

  /* Gives the key part of each id in turn. A repeated id gets a number behind a `#`, which no
     escaped id holds. */
  function keyParts() {
    var seen = new Map();
    return function (id) {
      var times = (seen.get(id) || 0) + 1;
      seen.set(id, times);
      return escaped(id) + (times > 1 ? "#" + times : "");
    };
  }

  /* What was chosen against the default, else the default. */
  function isOpen(chosen, fold, defaultOpen) {
    return typeof chosen[fold] === "boolean" ? chosen[fold] : defaultOpen;
  }

  function sectionOpen(chosen) {
    return isOpen(chosen, SECTION, false);
  }

  function isFolds(value) {
    return (
      isRecord(value) &&
      Object.keys(value).every(function (fold) {
        return typeof value[fold] === "boolean";
      })
    );
  }

  /* The memory of folds is a list of `[slug, chosen]`, the slug used last at its end. */
  function readFolds(stored) {
    var value;
    try {
      value = JSON.parse(stored);
    } catch (error) {
      return [];
    }
    var known =
      Array.isArray(value) &&
      value.every(function (entry) {
        return Array.isArray(entry) && isText(entry[0]) && isFolds(entry[1]);
      });
    return known ? value.slice(-REMEMBERED_SLUGS) : [];
  }

  function foldsText(memory) {
    return JSON.stringify(memory);
  }

  function chosenFolds(memory, slug) {
    var entry = memory.find(function (candidate) {
      return candidate[0] === slug;
    });
    return entry ? entry[1] : {};
  }

  /* The memory after the user folded or unfolded `fold`: only what differs from the default is
     kept, for the slugs used last. */
  function toggled(memory, slug, fold, defaultOpen) {
    var chosen = Object.assign({}, chosenFolds(memory, slug));
    var open = !isOpen(chosen, fold, defaultOpen);
    if (open === defaultOpen) delete chosen[fold];
    else chosen[fold] = open;
    var others = memory.filter(function (entry) {
      return entry[0] !== slug;
    });
    if (Object.keys(chosen).length) others.push([slug, chosen]);
    return others.slice(-REMEMBERED_SLUGS);
  }

  function taskRows(phaseKey, tasks) {
    var keyPart = keyParts();
    var done = completedIds(tasks);
    return tasks.map(function (task) {
      return {
        key: phaseKey + "/task/" + keyPart(task.id),
        kind: "task",
        mark: markOfTask(task, done),
        id: task.id,
        title: task.title || "",
        type: task.type === "verification" ? task.type : null,
        model: task.model || null,
        outcome: task.outcome ? task.outcome.replace(/_/g, " ") : null,
        decision: task.decision || null,
      };
    });
  }

  /* The rows below the section's line, in order, for an unfolded section: `plan` is null until it
     has arrived, `chosen` the folds remembered for its slug, `items` the session's. A row holds all
     it shows. A row that can be folded has `foldable`, `open` and `defaultOpen`, and its `key` is
     its fold key. */
  function rows(plan, chosen, items) {
    if (!plan)
      return [{ key: "loading", kind: "loading", text: "Loading the plan" }];
    if (!plan.phases.length) {
      return plan.problem
        ? []
        : [{ key: "note", kind: "note", text: "No phases in the plan" }];
    }

    var keyPart = keyParts();
    var keys = new Map(
      plan.phases.map(function (phase) {
        return [phase, "phase/" + keyPart(phase.id)];
      }),
    );
    var done = completedIds(plan.phases);
    var first = plan.phases.find(function (phase) {
      return phase.status === "in_progress";
    });

    function phaseRows(phase) {
      var key = keys.get(phase);
      var tasks = phase.tasks || [];
      var foldable = tasks.length > 0;
      var defaultOpen = phase === first;
      var open = foldable && isOpen(chosen, key, defaultOpen);
      var pr = pullRequest(phase, items);
      var row = {
        key: key,
        kind: "phase",
        foldable: foldable,
        open: open,
        defaultOpen: defaultOpen,
        mark: markOfPhase(phase, done),
        label: "Phase " + phase.id,
        title: phase.title || "",
        tasks: taskCountText(phase),
        pr: pr,
        branch: pr ? null : phase.branch || null,
        problem: phase.problem || null,
      };
      return open ? [row].concat(taskRows(key, tasks)) : [row];
    }

    var grouped = groups(plan);
    var result = grouped.open.flatMap(phaseRows);
    if (!grouped.completed.length) return result;
    var open = isOpen(chosen, COMPLETED, false);
    result.push({
      key: COMPLETED,
      kind: "completed",
      foldable: true,
      open: open,
      defaultOpen: false,
      label: grouped.completedLabel,
    });
    return open ? result.concat(grouped.completed.flatMap(phaseRows)) : result;
  }

  return {
    SECTION: SECTION,
    isSummary: isSummary,
    isPlan: isPlan,
    lineOf: lineOf,
    groups: groups,
    countTasks: countTasks,
    taskCountText: taskCountText,
    phaseMark: phaseMark,
    taskMark: taskMark,
    prItem: prItem,
    sectionOpen: sectionOpen,
    readFolds: readFolds,
    foldsText: foldsText,
    chosenFolds: chosenFolds,
    toggled: toggled,
    rows: rows,
  };
});
