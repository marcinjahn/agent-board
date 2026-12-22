/* The page's rules on items: which command blocks and answer options an item shows, what its copy
   controls copy and are called, what a search looks through, and how the pull requests divide into those still to merge and those
   finished. An item is whatever a stored board holds, so no field is taken to be well formed. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.ItemRules = factory();
})(this, function () {
  "use strict";

  function isRecord(value) {
    return !!value && typeof value === "object";
  }

  function record(value) {
    return isRecord(value) ? value : {};
  }

  /* An object is no text: converting one can even throw, when the stored JSON names its own
     `toString`. */
  function str(value) {
    return value == null || typeof value === "object" ? "" : String(value);
  }

  function orderOf(item) {
    return Number(str(item.order)) || 0;
  }

  function byOrder(a, b) {
    return orderOf(a) - orderOf(b) || str(a.id).localeCompare(str(b.id));
  }

  function finishedAt(item) {
    return str(item.resolvedAt) || str(item.updatedAt);
  }

  /* Numbers each entry by its place in the full list, so searching never renumbers. */
  function numbered(items, matches) {
    return items
      .map(function (item, index) {
        return { item: item, n: index + 1 };
      })
      .filter(function (entry) {
        return matches(entry.item);
      });
  }

  function isClosed(item) {
    return item.status === "done" || item.status === "dropped";
  }

  function isFinishedPr(item) {
    var it = record(item);
    return (
      it.kind === "pr" &&
      (isClosed(it) || it.prState === "merged" || it.prState === "closed")
    );
  }

  function finishedMark(item) {
    if (item.prState === "merged") return "✓";
    if (item.prState === "closed") return "×";
    return item.status === "done" ? "✓" : "×";
  }

  function latestFirst(a, b) {
    return (
      finishedAt(b).localeCompare(finishedAt(a)) ||
      str(a.id).localeCompare(str(b.id))
    );
  }

  function pullRequests(items, matches) {
    var all = (Array.isArray(items) ? items : []).filter(function (item) {
      return isRecord(item) && item.kind === "pr";
    });
    var toMerge = all
      .filter(function (item) {
        return !isFinishedPr(item);
      })
      .sort(byOrder);
    var finished = all
      .filter(function (item) {
        return isFinishedPr(item) && matches(item);
      })
      .sort(latestFirst)
      .map(function (item) {
        return { item: item, n: finishedMark(item) };
      });
    return { toMerge: numbered(toMerge, matches), finished: finished };
  }

  function commandBlocks(item) {
    var commands = record(item).commands;
    if (!Array.isArray(commands)) return [];
    return commands
      .filter(function (block) {
        return (
          isRecord(block) && typeof block.text === "string" && block.text !== ""
        );
      })
      .map(function (block) {
        return {
          label: typeof block.label === "string" ? block.label : "",
          text: block.text,
        };
      });
  }

  function shownBlocks(item) {
    var it = record(item);
    return isClosed(it) || isFinishedPr(it) ? [] : commandBlocks(it);
  }

  function options(item) {
    var list = record(item).options;
    if (!Array.isArray(list)) return [];
    return list.map(function (option) {
      return {
        label: str(record(option).label),
        detail: freeText(record(option).detail),
      };
    });
  }

  /* Whether the item still has this `option` at this place, as the user was shown it. */
  function hasOption(item, index, option) {
    var now = options(item)[index];
    return !!now && now.label === option.label && now.detail === option.detail;
  }

  /* A copy control is its button id (`key`), what it copies (`text`), and what its button reads
     and is named while it is not the one copied last (`idle`; a null name leaves the button to be
     named by its text). */
  function idControl(item) {
    var id = str(record(item).id);
    return {
      key: "id-" + id,
      text: id,
      idle: {
        text: id,
        name: "Copy this item's id, to name it to its session",
      },
    };
  }

  function blockControls(item) {
    var id = str(record(item).id);
    return shownBlocks(item).map(function (block, index) {
      return {
        key: "cmd-" + id + "-" + index,
        label: block.label,
        text: block.text,
        idle: {
          text: "Copy",
          name: block.label ? "Copy: " + block.label : "Copy command",
        },
      };
    });
  }

  /* The item as a prompt for any agent, whether or not it knows this board: the last lines tell it
     how to hand the item back once it has done the task. `link` is the item's URL if it is safe to
     open, else null. */
  function agentControl(item, context) {
    var it = record(item);
    var lines = [str(it.title)];
    if (it.why) lines.push("", str(it.why));
    if (it.unblocks) lines.push("Unblocks: " + str(it.unblocks));
    if (context.link) lines.push(context.link);
    shownBlocks(it).forEach(function (block, index) {
      lines.push("");
      if (index === 0) lines.push("Commands:");
      if (block.label) lines.push(block.label);
      lines.push(block.text);
    });
    lines.push(
      "",
      "This task is an item on a session board. Once you have done it and checked that it worked, mark it done there, with one line on what you did:",
      context.doneCommand,
    );
    return {
      key: "copy-" + str(it.id),
      text: lines.join("\n"),
      idle: { text: "Copy for agent", name: null },
    };
  }

  function isCopied(copied, control) {
    return copied === control.key;
  }

  function copyLabel(copied, control) {
    if (!isCopied(copied, control)) return control.idle;
    return { text: "Copied", name: control.idle.name && "Copied" };
  }

  function searchText(item, extras) {
    var it = record(item);
    var parts = [
      it.title,
      it.why,
      it.unblocks,
      it.note,
      it.linkLabel,
      record(it.user).answer,
      it.id,
    ];
    commandBlocks(it).forEach(function (block) {
      parts.push(block.label, block.text);
    });
    return parts
      .concat(extras || [])
      .map(str)
      .join(" ")
      .toLowerCase();
  }

  function freeText(value) {
    return str(value).trim();
  }

  return {
    commandBlocks: commandBlocks,
    shownBlocks: shownBlocks,
    options: options,
    hasOption: hasOption,
    idControl: idControl,
    blockControls: blockControls,
    agentControl: agentControl,
    isCopied: isCopied,
    copyLabel: copyLabel,
    searchText: searchText,
    freeText: freeText,
    isFinishedPr: isFinishedPr,
    pullRequests: pullRequests,
    byOrder: byOrder,
    finishedAt: finishedAt,
    numbered: numbered,
  };
});
