/* How the page brings a list it shows up to date without building it again: the steps that turn one
   keyed list into another, the mark that says whether a row would still be drawn the same, and the
   correction, the one scroll after an update that keeps what is on screen where it was. A row is
   `{ key, mark }`, its key unique in its list. An item is whatever a stored board holds, so no
   field is taken to be well formed. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.ListUpdate = factory();
})(this, function () {
  "use strict";

  /* Fields of an item that draw nothing, or that reach a row only through its delivery hint. They
     are named to be left out, so that a field unknown here replaces a row once too often rather
     than leaving it stale. */
  var UNDRAWN = [
    "seq",
    "requestSeq",
    "requestedAt",
    "updatedAt",
    "order",
    "pending",
    "deliveries",
    "woken",
    "unconfirmed",
    "typed",
    "automatic",
    "prStateRead",
  ];
  var UNDRAWN_OF_USER = ["seq"];

  /* Not JSON, so no item's mark can equal it. */
  var WRITING = "writing";

  function isRecord(value) {
    return !!value && typeof value === "object" && !Array.isArray(value);
  }

  /* Without a prototype, a stored `__proto__` field stays a field. */
  function without(record, names) {
    var rest = Object.create(null);
    Object.keys(record).forEach(function (name) {
      if (names.indexOf(name) < 0) rest[name] = record[name];
    });
    return rest;
  }

  function drawn(item) {
    if (!isRecord(item)) return item;
    var rest = without(item, UNDRAWN);
    if (isRecord(rest.user)) rest.user = without(rest.user, UNDRAWN_OF_USER);
    return rest;
  }

  function sortedFields(name, value) {
    if (!isRecord(value)) return value;
    var sorted = Object.create(null);
    Object.keys(value)
      .sort()
      .forEach(function (field) {
        sorted[field] = value[field];
      });
    return sorted;
  }

  /* `delivery` is what the row shows of the user's answer, its buttons included. While the row's item
     is being written the mark stays the same whatever the item holds, so the row is replaced only
     when the writing starts and when it ends. */
  function rowMark(row) {
    if (row.writing) return WRITING;
    return JSON.stringify(
      [drawn(row.item), row.delivery, !!row.editing, !!row.ended],
      sortedFields,
    );
  }

  /* The positions in `values`, which are distinct numbers, of one longest increasing
     subsequence. */
  function longestIncreasing(values) {
    /* ends[n] is where the lowest-ending increasing run of length n + 1 ends. */
    var ends = [];
    var previous = [];
    values.forEach(function (value, index) {
      var low = 0;
      var high = ends.length;
      while (low < high) {
        var middle = (low + high) >> 1;
        if (values[ends[middle]] < value) low = middle + 1;
        else high = middle;
      }
      previous[index] = low > 0 ? ends[low - 1] : -1;
      ends[low] = index;
    });
    var run = [];
    var at = ends.length ? ends[ends.length - 1] : -1;
    for (; at >= 0; at = previous[at]) run.push(at);
    return run.reverse();
  }

  function byKey(rows) {
    var index = Object.create(null);
    rows.forEach(function (row, place) {
      index[row.key] = { place: place, mark: row.mark };
    });
    return index;
  }

  /* The steps, to be applied from first to last, that turn the list `before` into the list
     `wanted`, with as few moves as can be. A row that stays as it is has none. The row named by a
     step's `before` (null: the end of the list) is by then where it will stay. */
  function steps(before, wanted) {
    var old = byKey(before);
    var next = byKey(wanted);
    var result = before
      .filter(function (row) {
        return !next[row.key];
      })
      .map(function (row) {
        return { type: "remove", key: row.key };
      });

    var kept = wanted.filter(function (row) {
      return old[row.key];
    });
    var unmoved = Object.create(null);
    longestIncreasing(
      kept.map(function (row) {
        return old[row.key].place;
      }),
    ).forEach(function (index) {
      unmoved[kept[index].key] = true;
    });

    /* From the end, so that what a row goes in front of is already placed. */
    var following = null;
    for (var i = wanted.length - 1; i >= 0; i--) {
      var key = wanted[i].key;
      if (!old[key]) {
        result.push({ type: "insert", key: key, before: following });
      } else {
        if (old[key].mark !== wanted[i].mark)
          result.push({ type: "replace", key: key });
        if (!unmoved[key])
          result.push({ type: "move", key: key, before: following });
      }
      following = key;
    }
    return result;
  }

  /* The key of the row whose place on screen says how far an update shifted the page, or null.
     `rows` are the rows before the update, from top to bottom, as `{ key, top, bottom }`; `area` is
     the visible `{ top, bottom }`; `applied` are all the steps the update made. */
  function lookedAt(rows, area, applied) {
    var lost = Object.create(null);
    var replaced = Object.create(null);
    applied.forEach(function (step) {
      if (step.type === "replace") replaced[step.key] = true;
      else lost[step.key] = true;
    });
    var candidates = rows.filter(function (row) {
      return row.top < area.bottom && row.bottom > area.top && !lost[row.key];
    });
    var steady = candidates.filter(function (row) {
      return !replaced[row.key] || row.top >= area.top;
    });
    /* A replaced row may have another height. With its top out of sight, holding the top would
       shift the part that is being read, so such a row serves only when there is no other. */
    var chosen = steady[0] || candidates[0];
    return chosen ? chosen.key : null;
  }

  /* `before` and `after` are the row's top edge around the update, `scroll` the scroll position
     before it, and `rest` what the last correction left over. Gives the `distance` to scroll by, 0
     for none, and the `rest` to carry when nothing is scrolled. */
  function correction(change) {
    if (change.scroll <= 0) return { distance: 0, rest: 0 };
    var distance = change.after - change.before + change.rest;
    if (Math.abs(distance) < 0.5) return { distance: 0, rest: distance };
    return { distance: distance, rest: 0 };
  }

  /* What is left of `distance` once the page has moved by `moved`. Browsers may round a scroll
     position to whole pixels, which leaves less than 1 px. More is left only where the page reached
     its top or its end, and paying that back later would be a jump of its own. */
  function restAfter(distance, moved) {
    var rest = distance - moved;
    return Math.abs(rest) < 1 ? rest : 0;
  }

  return {
    steps: steps,
    rowMark: rowMark,
    lookedAt: lookedAt,
    correction: correction,
    restAfter: restAfter,
  };
});
