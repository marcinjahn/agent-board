/* The values the browser remembers for the page were stored under the program's earlier name. They
   are copied to the keys of the present one, and the old keys are left as they are, so that an
   earlier page served again still finds its values. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.StorageCarryOver = factory();
})(this, function () {
  "use strict";

  var OLD_PREFIX = "session-board.";
  var NEW_PREFIX = "agent-board.";

  /* What the keys are called after their prefix. A key added from now on has no earlier value and
     does not belong here. */
  var NAMES = [
    "browser-notifications",
    "turn-notifications",
    "notified",
    "views",
    "terminal",
    "sessions",
    "split",
    "deployments-folds",
    "initiative-folds",
  ];

  /* `read(key)` gives the stored text or null, `write(key, text)` stores it. A value already
     stored under a new key is newer than the old one and stays. A key the storage refuses is
     skipped. */
  function carryOver(read, write) {
    NAMES.forEach(function (name) {
      try {
        if (read(NEW_PREFIX + name) !== null) return;
        var value = read(OLD_PREFIX + name);
        if (value !== null) write(NEW_PREFIX + name, value);
      } catch (e) {}
    });
  }

  return {
    NAMES: NAMES,
    carryOver: carryOver,
  };
});
