/* The page's rules for custom views, the named blocks of a session's Decisions view that only some
   sessions have: which view modules there are, which of them a session draws and what they add to
   its title, the rows of a view in its frame, the mark of a row, and which parts of a view are
   unfolded and what of that is remembered.

   The view contract, what a module of `views/` gives and is given, is defined in
   `docs/custom-views.md`. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.Views = factory();
})(this, function () {
  "use strict";

  var REQUIRED = {
    name: "string",
    summary: "function",
    model: "function",
    draw: "function",
  };
  var REMEMBERED_SCOPES = 50;

  /* The keys of the rows that the frame puts into every view, which no module may use. */
  var FRAME_KEYS = { head: "section", empty: "empty" };
  var ALL_OPEN = {
    open: function () {
      return true;
    },
  };

  var modules = [];

  function register(view) {
    Object.keys(REQUIRED).forEach(function (member) {
      if (typeof view[member] !== REQUIRED[member] || !view[member])
        throw new Error(
          "a view module needs the " +
            REQUIRED[member] +
            " '" +
            member +
            "'" +
            (member === "name" ? "" : ", which '" + view.name + "' lacks"),
        );
    });
    if (named(modules, view.name))
      throw new Error("two view modules are named '" + view.name + "'");
    modules.push(view);
  }

  function registered() {
    return modules.slice();
  }

  function named(views, name) {
    return views.find(function (view) {
      return view.name === name;
    });
  }

  /* The modules among `views` that the session's Decisions view draws, in the order the session
     names them. A name without a module is one of a newer server. */
  function compose(session, views) {
    var names = session && Array.isArray(session.views) ? session.views : [];
    return names
      .map(function (name) {
        return named(views, name);
      })
      .filter(Boolean);
  }

  /* The modules among `views` that the session declared, in the order it names them. */
  function declared(session, views) {
    var names = Array.isArray(session.declaredViews) ? session.declaredViews : [];
    return names
      .map(function (name) {
        return named(views, name);
      })
      .filter(Boolean);
  }

  /* The words that the views the session declared add to its title. */
  function labels(session, views) {
    return declared(session, views)
      .map(function (view) {
        return view.label;
      })
      .filter(Boolean);
  }

  /* Whether the session declared a view that takes requests from outside, so that it waits on
     input. */
  function takesRequests(session, views) {
    return declared(session, views).some(function (view) {
      return !!view.takesRequests;
    });
  }

  /* The kinds of the items that are rows of a view, which the page's own lists leave out. */
  function itemKinds(views) {
    return views
      .map(function (view) {
        return view.itemKind;
      })
      .filter(Boolean);
  }

  /* A row of a view's model holds exactly what is drawn of it, so the mark is made of all of it but
     the mark itself and `defaultOpen`, which only says what folding the row is remembered as. */
  function rowMark(row) {
    var drawn = Object.assign({}, row);
    delete drawn.rowMark;
    delete drawn.defaultOpen;
    return JSON.stringify(drawn);
  }

  function marked(row) {
    row.rowMark = rowMark(row);
    return row;
  }

  /* A view in its frame: its `rows` from top to bottom, the head first, and the `scope` its folds
     are remembered under. Null where the view is not drawn: it does not know what the session holds,
     or a search finds nothing in it. `shown` has the `session` with its items, the `detail` held (or
     null), the view's `memory` of folds and the `terms` of the search. */
  function framed(view, shown) {
    var searching = shown.terms.length > 0;
    if (searching && !view.search) return null;
    var summary = view.summary(shown.session);
    if (summary === null) return null;
    var scope = view.foldScope ? view.foldScope(summary) : shown.session.id;
    var unfolded = searching
      ? ALL_OPEN
      : folds(chosenFolds(shown.memory, scope));
    var defaultOpen = !view.startsFolded;
    var open = unfolded.open(FRAME_KEYS.head, defaultOpen);
    var model = view.model(summary, shown.detail, unfolded);
    var notes = (model.notes || []).map(noteOf);
    var rows = open ? model.rows : [];
    if (searching) {
      rows = rows.filter(function (row) {
        return view.search(row, shown.terms);
      });
      if (!rows.length) return null;
    }
    /* A note with a tone already says why there is nothing to show. */
    if (open && !rows.length && !notes.some(hasTone))
      rows = [marked({ key: FRAME_KEYS.empty, text: model.empty })];
    var head = marked({
      key: FRAME_KEYS.head,
      foldable: true,
      open: open,
      defaultOpen: defaultOpen,
      title: model.title,
      count: model.count,
      notes: notes,
    });
    return { scope: scope, rows: [head].concat(rows) };
  }

  /* A note is a text, or a text with a `tone` and the time it holds `since`. */
  function noteOf(note) {
    return typeof note === "string"
      ? { text: note, tone: null, since: null }
      : { text: note.text, tone: note.tone || null, since: note.since || null };
  }

  function hasTone(note) {
    return note.tone !== null;
  }

  /* What was chosen against the default, else the default. */
  function folds(chosen) {
    return {
      open: function (key, byDefault) {
        return typeof chosen[key] === "boolean" ? chosen[key] : byDefault;
      },
    };
  }

  function isRecord(value) {
    return !!value && typeof value === "object" && !Array.isArray(value);
  }

  function isFolds(value) {
    return (
      isRecord(value) &&
      Object.keys(value).every(function (fold) {
        return typeof value[fold] === "boolean";
      })
    );
  }

  /* The memory of folds is a list of `[scope, chosen]`, the scope used last at its end. */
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
        return (
          Array.isArray(entry) &&
          typeof entry[0] === "string" &&
          isFolds(entry[1])
        );
      });
    return known ? value.slice(-REMEMBERED_SCOPES) : [];
  }

  function foldsText(memory) {
    return JSON.stringify(memory);
  }

  function chosenFolds(memory, scope) {
    var entry = memory.find(function (candidate) {
      return candidate[0] === scope;
    });
    return entry ? entry[1] : {};
  }

  /* The memory after the user folded or unfolded `fold`: only what differs from the default is
     kept, for the scopes used last. */
  function toggled(memory, scope, fold, defaultOpen) {
    var chosen = Object.assign({}, chosenFolds(memory, scope));
    var open = !folds(chosen).open(fold, defaultOpen);
    if (open === defaultOpen) delete chosen[fold];
    else chosen[fold] = open;
    var others = memory.filter(function (entry) {
      return entry[0] !== scope;
    });
    if (Object.keys(chosen).length) others.push([scope, chosen]);
    return others.slice(-REMEMBERED_SCOPES);
  }

  /* The memory `stored`, which another tab may have written since, with `scope` as it is in
     `memory`. */
  function mergedFolds(stored, memory, scope) {
    return stored
      .filter(function (entry) {
        return entry[0] !== scope;
      })
      .concat(
        memory.filter(function (entry) {
          return entry[0] === scope;
        }),
      )
      .slice(-REMEMBERED_SCOPES);
  }

  return {
    register: register,
    registered: registered,
    compose: compose,
    labels: labels,
    takesRequests: takesRequests,
    itemKinds: itemKinds,
    FRAME_KEYS: FRAME_KEYS,
    framed: framed,
    rowMark: rowMark,
    folds: folds,
    readFolds: readFolds,
    foldsText: foldsText,
    chosenFolds: chosenFolds,
    toggled: toggled,
    mergedFolds: mergedFolds,
  };
});
