/* The page's rules on items: which command blocks and answer options an item shows, what its copy
   controls copy and are called, what a search looks through, how the pull requests divide into those
   still to merge and those finished, and what became of the answer the user gave on an item or of the
   deployment requested of it. An item is whatever a stored board holds, so no field is taken to be
   well formed. */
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

  function answerControl(item) {
    var it = record(item);
    return {
      key: "cpa-" + str(it.id),
      text: str(record(it.user).answer),
      idle: { text: "Copy answer", name: null },
    };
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

  var PULL_URL = /^https:\/\/github\.com\/([^\/]+\/[^\/]+)\/pull\/(\d+)/;

  /* What names the pull request of an item: its repo and number, read from its address where the
     item does not name them, else empty. */
  function pullRef(item) {
    var it = record(item);
    var fromUrl = PULL_URL.exec(str(it.url)) || [];
    var repo = str(it.repo) || str(fromUrl[1]);
    var number = str(it.number || fromUrl[2]);
    return repo + (number ? "#" + number : "");
  }

  /* All that a search looks through in an item, in lower case. */
  function searchText(item) {
    var it = record(item);
    var parts = [
      it.title,
      it.why,
      it.unblocks,
      it.note,
      it.linkLabel,
      record(it.user).answer,
      it.id,
      pullRef(it),
    ];
    commandBlocks(it).forEach(function (block) {
      parts.push(block.label, block.text);
    });
    (Array.isArray(it.runs) ? it.runs : []).forEach(function (run) {
      parts.push(record(run).label, record(run).stage);
    });
    return parts.map(str).join(" ").toLowerCase();
  }

  /* Whether every one of the `terms` of a search is in `text`; both are in lower case. */
  function found(text, terms) {
    return terms.every(function (term) {
      return text.indexOf(term) >= 0;
    });
  }

  function freeText(value) {
    return str(value).trim();
  }

  /* What the server says of a typed delivery, in an item's `typed`. A value that is not here reads
     as none. */
  var TYPED = {
    sending: { tone: "", text: "Sending." },
    delivered: { tone: "", text: "Delivered." },
    failed: { tone: "bad", text: "Could not deliver.", sendAgain: true },
    unconfirmed: { tone: "warn", text: "Sent, not confirmed.", sendAgain: true },
  };

  function typedState(item) {
    return Object.prototype.hasOwnProperty.call(TYPED, str(item.typed))
      ? str(item.typed)
      : null;
  }

  function takesAnswer(item) {
    return item.kind === "action" || item.kind === "decision";
  }

  function handedBack(item) {
    var user = record(item.user);
    return item.kind === "decision" ? !!str(user.answer) : !!user.done;
  }

  /* How far the server got in handing an answer to the session, where typed delivery has not
     said. */
  function waiting(item, session) {
    var deliveries = Number(str(item.deliveries)) || 0;
    if (!item.pending) return { tone: "", text: "Claude has seen it." };
    if (session.typedDelivery === true && !deliveries) return TYPED.sending;
    if (item.unconfirmed)
      return {
        tone: "bad",
        text:
          "Claude was told " +
          deliveries +
          " times and has not responded. Tell it in its terminal.",
      };
    if (!session.live)
      return {
        tone: "warn",
        text: "The session has ended. Claude sees this only when it is resumed.",
      };
    if (item.woken)
      return { tone: "", text: "Delivered. Waiting for Claude to confirm." };
    /* Not yet with Claude: no watcher has it, or one has it and has not ended with it. A
       session without a watcher is between two for a moment after every report, so this
       warns only when the tab says "Not watching the board" too. */
    if (!session.unwatched)
      return { tone: "", text: "Claude gets it in a moment." };
    if (deliveries > 0)
      return {
        tone: "warn",
        text: "Claude's watcher took this and stopped before telling Claude. Tell it in its terminal.",
      };
    return {
      tone: "warn",
      text: "Claude is working but not watching the board. It sees this when it next checks.",
    };
  }

  /* What became of the user's answer on the item, or null when there is nothing to say of one:
     `typed` is the state of its typed delivery or null, `tone` and `text` are what is said,
     `trouble` whether that warns, and `sendAgain` whether the user may have it sent once more.
     Of a closed item only that its typed delivery arrived is said. */
  function answerDelivery(item, session) {
    var it = record(item);
    if (!takesAnswer(it)) return null;
    var typed = typedState(it);
    if (isClosed(it) ? typed !== "delivered" : !handedBack(it)) return null;
    return deliveryOf(it, session);
  }

  /* What became of the request to deploy the item, in the shape of answerDelivery(), or null when
     the item is not one that waits for its hub to act on a request. */
  function requestDelivery(item, session) {
    var it = record(item);
    if (it.kind !== "deploy" || it.deployState !== "requested" || isClosed(it))
      return null;
    return deliveryOf(it, session);
  }

  function deliveryOf(item, session) {
    var typed = typedState(item);
    var said = typed ? TYPED[typed] : waiting(item, record(session));
    return {
      typed: typed,
      tone: said.tone,
      text: said.text,
      trouble: said.tone !== "",
      sendAgain: !!said.sendAgain,
    };
  }

  /* Whether the user may close the decision without answering it. `shown` is the answerDelivery()
     the row shows, or null while it shows the answer controls. An earlier server would take the
     call for an empty answer, so `closesDecisions` is the board payload's word that it does not. */
  function offersClose(item, shown, closesDecisions) {
    var it = record(item);
    return (
      closesDecisions === true &&
      it.kind === "decision" &&
      !isClosed(it) &&
      (!shown || shown.sendAgain)
    );
  }

  /* Whether the session is one that does not watch its board. With typed delivery no answer waits
     for a watcher. */
  function isNotWatching(session) {
    var s = record(session);
    return !!s.live && !!s.unwatched && s.typedDelivery !== true;
  }

  return {
    answerDelivery: answerDelivery,
    requestDelivery: requestDelivery,
    offersClose: offersClose,
    isNotWatching: isNotWatching,
    commandBlocks: commandBlocks,
    shownBlocks: shownBlocks,
    options: options,
    hasOption: hasOption,
    idControl: idControl,
    answerControl: answerControl,
    handedBack: handedBack,
    blockControls: blockControls,
    agentControl: agentControl,
    isCopied: isCopied,
    copyLabel: copyLabel,
    pullRef: pullRef,
    searchText: searchText,
    found: found,
    freeText: freeText,
    isFinishedPr: isFinishedPr,
    pullRequests: pullRequests,
    byOrder: byOrder,
    finishedAt: finishedAt,
    numbered: numbered,
  };
});
