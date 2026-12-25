/* The rules of which browser notifications are due, from a session as `GET /api/board` has it on,
   and of what needs the user in one. The page keeps the browser's side: the stored switches and
   record, the timer and the notifications themselves. The server makes the same notices from the
   same payload (`crates/board-core/src/notices.rs`); the cases in `tests/page/fixtures/notices/`
   hold both to them.

   A notice is what one session may notify of in one kind: `{sid, title, kind, keys, entries}`.
   `entries` are what can make it new, `{key, id, text}` each, and `keys` are all the keys it is
   known by. The record holds, for every tab of the origin, each key a tab has shown or notified of
   and when. A key is known when the tab saw it at its previous poll or the record holds it. */
(function (root, factory) {
  if (typeof module === "object" && module.exports)
    module.exports = factory(
      require("./item-rules.js"),
      require("./mirrored-items.js"),
    );
  else root.NotificationRules = factory(root.ItemRules, root.MirroredItems);
})(this, function (ItemRules, MirroredItems) {
  "use strict";

  var ITEMS = "items";
  var BLOCKED = "blocked";
  var TURN = "turn";

  var BLOCKED_TEXT = "Blocked in the terminal";
  var TURN_TEXTS = {
    finished: "Its turn ended",
    error: "Its turn stopped on an error",
  };

  function has(object, key) {
    return Object.prototype.hasOwnProperty.call(object, key);
  }

  function text(value) {
    return typeof value === "string" ? value : "";
  }

  /* A field of the payload as the page writes it. */
  function str(value) {
    return typeof value === "string"
      ? value
      : value == null
        ? ""
        : String(value);
  }

  function isEnded(session) {
    return !session.live;
  }

  function onBoard(session) {
    return !session.archived && !isEnded(session);
  }

  function displayedTitle(session) {
    return str(session.displayedTitle) || "Untitled session";
  }

  function isOpen(item) {
    return item.status !== "done" && item.status !== "dropped";
  }

  function isOpenActionOrDecision(item) {
    return (item.kind === "action" || item.kind === "decision") && isOpen(item);
  }

  function openActionsAndDecisions(items) {
    return items.filter(isOpenActionOrDecision).sort(ItemRules.byOrder);
  }

  /* What needs the user: open actions and decisions not yet handed back. */
  function needsYou(items) {
    return openActionsAndDecisions(items).filter(function (item) {
      return !ItemRules.handedBack(item);
    });
  }

  /* A session of the payload, with its stored `items`, as notices() takes it. */
  function noticeInput(session, items) {
    var ended = !onBoard(session);
    return {
      id: session.id,
      title: displayedTitle(session),
      ended: ended,
      items: needsYou(items || []).map(function (item) {
        return { id: item.id, title: str(item.title) };
      }),
      derivedState: session.derivedState,
      mirrored: MirroredItems.open(session, ended).map(function (item) {
        return { id: item.id, text: MirroredItems.summary(item) };
      }),
    };
  }

  function keyOf(entry) {
    return entry.key;
  }

  function notice(session, kind, entries, otherKeys) {
    return {
      sid: session.id,
      title: session.title,
      kind: kind,
      keys: otherKeys.concat(entries.map(keyOf)),
      entries: entries,
    };
  }

  function itemsNotice(session) {
    var entries = session.items.map(function (item) {
      return {
        key: session.id + "/" + item.id,
        id: item.id,
        text: item.title || "Untitled item",
      };
    });
    return entries.length ? notice(session, ITEMS, entries, []) : null;
  }

  /* The key of the block itself is known together with those of its mirrored items, so a block whose
     items the server forgot in a restart is not new. */
  function blockedNotice(session, derived) {
    var since = text(derived.since);
    if (derived.state !== "blocked" || !since) return null;
    var key = session.id + "/blocked/" + since;
    if (!session.mirrored.length)
      return notice(
        session,
        BLOCKED,
        [{ key: key, id: since, text: BLOCKED_TEXT }],
        [],
      );
    var entries = session.mirrored.map(function (item) {
      return {
        key: session.id + "/" + item.id,
        id: item.id,
        text: item.text || BLOCKED_TEXT,
      };
    });
    return notice(session, BLOCKED, entries, [key]);
  }

  function turnNotice(session, derived) {
    var since = text(derived.since);
    var reason = text(derived.reason);
    if (derived.state !== "your_turn" || !has(TURN_TEXTS, reason) || !since)
      return null;
    var entry = {
      key: session.id + "/turn/" + since,
      id: since,
      text: TURN_TEXTS[reason],
    };
    return notice(session, TURN, [entry], []);
  }

  /* The notices of a board, in the order of its sessions. A session is what input() makes of one:
     `{id, title, ended, items, derivedState, mirrored}`: `items` are the stored items that need the
     user, `{id, title}`; `derivedState` is the payload's, if any; `mirrored` are the open mirrored
     items, oldest first, `{id, text}` with the one line that says what waits. */
  function notices(sessions) {
    var all = [];
    sessions.forEach(function (session) {
      if (session.ended) return;
      var derived = session.derivedState || {};
      all.push(
        itemsNotice(session),
        blockedNotice(session, derived),
        turnNotice(session, derived),
      );
    });
    return all.filter(Boolean);
  }

  /* The kinds that are on. `switches`: `needsYou` for items and blocks, `turnEnded` for ended
     turns. */
  function kindsOn(switches) {
    return (switches.needsYou ? [ITEMS, BLOCKED] : []).concat(
      switches.turnEnded ? [TURN] : [],
    );
  }

  function ofKinds(all, kinds) {
    return all.filter(function (one) {
      return kinds.indexOf(one.kind) !== -1;
    });
  }

  function keySet(all) {
    var keys = Object.create(null);
    all.forEach(function (one) {
      one.keys.forEach(function (key) {
        keys[key] = true;
      });
    });
    return keys;
  }

  function entryKeySet(all) {
    var keys = Object.create(null);
    all.forEach(function (one) {
      one.entries.forEach(function (entry) {
        keys[entry.key] = true;
      });
    });
    return keys;
  }

  function copyOf(record) {
    return Object.assign(Object.create(null), record);
  }

  /* The notices with only the entries `isDue` picks, without those that have none left. */
  function withEntries(all, isDue) {
    return all
      .map(function (one) {
        return Object.assign({}, one, { entries: one.entries.filter(isDue) });
      })
      .filter(function (one) {
        return one.entries.length > 0;
      });
  }

  /* What one poll leads to: `{record, settle}`, the record to write, null for none, and the notices
     to hand to settle() after the settle time. `input` is `{previous, current, record, kinds,
     hidden, startedAt, now}`: the notices of the previous poll, null at the first, and of this one,
     each of every kind whether on or not, so that switching a kind on notifies of nothing old; the
     kinds that are on; whether the page is hidden; when the fetch of this board began and the time
     now, in milliseconds. */
  function poll(input) {
    if (!input.kinds.length) return { record: null, settle: [] };
    var record = copyOf(input.record);
    var current = keySet(input.current);
    var on = ofKinds(input.current, input.kinds);
    /* Only entries older than this board can be judged by it: a newer one may be for something
       another tab saw after this board was fetched. */
    Object.keys(record).forEach(function (key) {
      if (!current[key] && !(record[key] >= input.startedAt))
        delete record[key];
    });
    if (!input.hidden) {
      Object.keys(keySet(on)).forEach(function (key) {
        if (!(key in record)) record[key] = input.now;
      });
      return { record: record, settle: [] };
    }
    if (!input.previous) return { record: record, settle: [] };
    var previous = keySet(input.previous);
    return {
      record: record,
      settle: withEntries(on, function (entry) {
        return !previous[entry.key] && !(entry.key in record);
      }),
    };
  }

  /* What is left of the notices a poll gave after the settle time: `{record, raise}`, the record to
     write, null for none, and the notices to raise. A hidden tab can poll before a visible tab in
     another window has recorded something new, so only what still holds and nobody has recorded by
     then is raised. `input` is `{waiting, current, record, kinds, hidden, now}`, `current` being
     the notices of the latest poll. */
  function settle(input) {
    if (!input.kinds.length || !input.hidden)
      return { record: null, raise: [] };
    var record = copyOf(input.record);
    /* By entry, so that a block whose mirrored item came after it is left to the item's notice. */
    var current = entryKeySet(input.current);
    var due = withEntries(
      ofKinds(input.waiting, input.kinds),
      function (entry) {
        return current[entry.key] && !(entry.key in record);
      },
    );
    due.forEach(function (one) {
      /* Of the items only those notified of: another tab may be about to notify of the others. */
      var keys = one.kind === ITEMS ? one.entries.map(keyOf) : one.keys;
      keys.forEach(function (key) {
        record[key] = input.now;
      });
    });
    return { record: record, raise: due };
  }

  function body(one) {
    if (one.kind === ITEMS && one.entries.length > 1)
      return one.entries.length + " items need you";
    return one.entries[one.entries.length - 1].text;
  }

  /* What the browser is given for a notice to raise: `{title, body, tag, sid, view}`. The tag lets a
     second tab that raises the same notification replace the first one. `view` is the view a click
     opens, null for the one remembered for the session. */
  function shown(one) {
    var ids = one.entries
      .map(function (entry) {
        return String(entry.id);
      })
      .sort()
      .join(",");
    return {
      title: one.title,
      body: body(one),
      tag:
        "agent-board " +
        one.sid +
        " " +
        (one.kind === ITEMS ? ids : one.kind + " " + ids),
      sid: one.sid,
      view: one.kind === BLOCKED ? "control" : null,
    };
  }

  return {
    str: str,
    isEnded: isEnded,
    onBoard: onBoard,
    displayedTitle: displayedTitle,
    isOpen: isOpen,
    openActionsAndDecisions: openActionsAndDecisions,
    needsYou: needsYou,
    input: noticeInput,
    notices: notices,
    kindsOn: kindsOn,
    poll: poll,
    settle: settle,
    shown: shown,
  };
});
