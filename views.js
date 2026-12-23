/* The page's rules for custom views, the named blocks of a session's Decisions view that only some
   sessions have: which view modules there are and which of them a session draws, the mark of a
   view's row, and which parts of a view are unfolded and what of that is remembered.

   A view module is a file of `views/`, which registers itself when the page loads it. */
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

  /* A row of a view's model holds exactly what is drawn of it, so all of it but the mark itself is
     what the mark is made of. */
  function rowMark(row) {
    var drawn = Object.assign({}, row);
    delete drawn.rowMark;
    return JSON.stringify(drawn);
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

  return {
    register: register,
    registered: registered,
    compose: compose,
    rowMark: rowMark,
    folds: folds,
    readFolds: readFolds,
    foldsText: foldsText,
    chosenFolds: chosenFolds,
    toggled: toggled,
  };
});
