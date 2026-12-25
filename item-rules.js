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

  /* `text` as one word of a shell command, quoted only when it holds more than a path needs. */
  function shellWord(text) {
    return /^[A-Za-z0-9\/._\-~+]+$/.test(text) ? text : "'" + text.replace(/'/g, "'\\''") + "'";
  }

  /* The command that marks an item done, run with the board's program `command`. */
  function doneCommand(command, sid, itemId) {
    return shellWord(command) + " done --session " + sid + " " + itemId + " '<what you did>'";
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
      "This task is an item on agent-board. Once you have done it and checked that it worked, mark it done there, with one line on what you did:",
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

  /* What a click that left an action's box `checked` asks of the server. The box can still show a
     tick the session has taken back by opening the item again, so of an `item` without a tick every
     click is a tick. */
  function tick(item, checked) {
    return { done: checked || !handedBack(record(item)) };
  }

  /* Whether the session has taken back the tick that the row of an action still shows: `drawn` is
     the item the row was built from, `item` the one the board has now. */
  function tickTakenBack(drawn, item) {
    var was = record(drawn);
    var now = record(item);
    return (
      was.kind === "action" &&
      handedBack(was) &&
      now.kind === "action" &&
      !isClosed(now) &&
      !handedBack(now)
    );
  }

  /* How far what the user gave on the open item got. Nothing can be typed into an ended session, so
     there its message is not offered to be sent again; the item offers that once the session is
     live. A resume does not by itself type a message that failed or was not confirmed, so the text
     says to send that one again. */
  function waiting(item, session, typed) {
    if (!item.pending) return { tone: "", text: "Claude has seen it." };
    var said = TYPED[typed || "sending"];
    if (!session.live)
      return {
        tone: "warn",
        text: said.sendAgain
          ? "The session has ended. Once it is resumed, send this again."
          : "The session has ended. Claude sees this only when it is resumed.",
      };
    return said;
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
    var said = isClosed(item)
      ? TYPED[typed]
      : waiting(item, record(session), typed);
    return {
      typed: typed,
      tone: said.tone,
      text: said.text,
      trouble: said.tone !== "",
      sendAgain: !!said.sendAgain,
    };
  }

  /* Whether the user may close the decision without answering it. `shown` is the answerDelivery()
     the row shows, or null while it shows the answer controls. */
  function offersClose(item, shown) {
    var it = record(item);
    return (
      it.kind === "decision" &&
      !isClosed(it) &&
      (!shown || shown.trouble)
    );
  }

  return {
    answerDelivery: answerDelivery,
    requestDelivery: requestDelivery,
    offersClose: offersClose,
    commandBlocks: commandBlocks,
    shownBlocks: shownBlocks,
    options: options,
    hasOption: hasOption,
    idControl: idControl,
    answerControl: answerControl,
    handedBack: handedBack,
    tick: tick,
    tickTakenBack: tickTakenBack,
    blockControls: blockControls,
    agentControl: agentControl,
    doneCommand: doneCommand,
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
