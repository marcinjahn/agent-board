(function () {
  "use strict";

  var POLL_MS = 2000;
  var PLAIN_TITLE = "agent-board";
  var COPIED_MS = 2000;
  var END_CONFIRM_MS = 5000;
  /* Longer than the board server's grace period and forced stage together. */
  var STARTING_END_MS = 20000;
  /* What the id of a starting session begins with; no sid holds a colon. */
  var STARTING = "starting:";
  var UNSAFE_FOR_CLAUDE =
    /[\u0000-\u001f\u007f-\u009f\u00ad\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff\ue000-\uf8ff]/g;
  var NOTIFY_PREF_KEY = "agent-board.browser-notifications";
  var TURN_NOTIFY_PREF_KEY = "agent-board.turn-notifications";
  var NOTIFIED_KEY = "agent-board.notified";
  /* The id the host gave this browser when a tap subscribed it to push notifications. */
  var PUSH_DEVICE_KEY = "agent-board.push-device";
  var PUSH_WAIT_MS = 30000;
  /* The type of the message service-worker.js sends for a tap on a notification. */
  var NOTIFICATION_TAPPED = "agent-board-notification";
  /* `name` is the switch as NotificationRules.kindsOn() takes it, `subject` what the button of
     the line switches. */
  var NOTIFY_SWITCHES = [
    {
      name: "needsYou",
      key: NOTIFY_PREF_KEY,
      label: "Browser notifications are ",
      subject: "browser notifications",
    },
    {
      name: "turnEnded",
      key: TURN_NOTIFY_PREF_KEY,
      label: "When a turn ends: ",
      subject: "notifications when a turn ends",
    },
  ];
  var SESSION_GONE = "Not opened: this session is no longer on the board.";
  var VIEWS_KEY = "agent-board.views";
  var TERMINAL_KEY = "agent-board.terminal";
  var HANDLE_KEYS_END_MS = 250;
  var TERMINAL_RETRY_S = [1, 2, 4, 8, 10];
  var TERMINAL_SILENT_MS = 10000;
  var TERMINAL_MIN_ROWS = 5;
  var CONTROL_BOTTOM_GAP = 8;
  var TERMINAL_TAP_SLOP = 10;
  /* The names of xterm.js's theme; the token of `brightRed` is --term-bright-red. */
  var TERMINAL_COLOURS = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "brightBlack",
    "brightRed",
    "brightGreen",
    "brightYellow",
    "brightBlue",
    "brightMagenta",
    "brightCyan",
    "brightWhite",
  ];
  var KEYS = [
    { label: "Esc", name: "Escape", key: "Escape", code: "Escape", keyCode: 27 },
    {
      label: "Shift-Tab",
      name: "Shift-Tab",
      key: "Tab",
      code: "Tab",
      keyCode: 9,
      shiftKey: true,
    },
    { label: "←", name: "Left arrow", key: "ArrowLeft", code: "ArrowLeft", keyCode: 37 },
    { label: "↑", name: "Up arrow", key: "ArrowUp", code: "ArrowUp", keyCode: 38 },
    { label: "↓", name: "Down arrow", key: "ArrowDown", code: "ArrowDown", keyCode: 40 },
    { label: "→", name: "Right arrow", key: "ArrowRight", code: "ArrowRight", keyCode: 39 },
    { label: "Enter", name: "Enter", key: "Enter", code: "Enter", keyCode: 13 },
    { label: "Ctrl-C", name: "Control-C", key: "c", code: "KeyC", keyCode: 67, ctrlKey: true },
  ];
  var ENTER = KEYS.find(function (spec) {
    return spec.key === "Enter";
  });
  var CTRL_V = { key: "v", code: "KeyV", keyCode: 86, ctrlKey: true };
  var SETTLE_MS = POLL_MS + 1000;

  var S = {
    phase: "loading", // loading | ready
    offline: false,
    shownBoard: "",
    reads: 0, // counts the reads of the board, in the order they were asked for
    shownRead: 0, // the number of the read shownBoard came with
    shownAddresses: "",
    phoneEntries: [],
    phoneNameEntry: null,
    phoneOpen: false,
    phoneSelected: "",
    command: "", // the path or name of the board's own program, as the board gives it
    images: null, // the board's {maxBytes, types} for images, if it takes any
    intake: new ImageAttach.ImageIntake(prepareImage), // the shown session's, too
    pending: new ImageAttach.PendingImages(), // the shown session's, like the message box's text
    sending: false, // a Send is putting images into the prompt
    pendingHeld: false, // the room the row of pending images takes must not change
    pendingPlacement: null, // what PageLayout.pendingRow() returned last
    pickerStale: false, // the open file chooser belongs to a session no longer shown
    statusUnderWay: false, // the image status is about work that still goes on
    imageRefusals: [], // sentences the image status shows whenever no such work goes on
    shownCount: 0,
    shownNotify: "",
    notifyAsking: false, // a tap on a notification switch is being carried out
    pushHost: null, // the last good answer of GET api/push
    pushFailure: null, // why the last subscribing failed, "" for no reason given
    pushOpening: null, // the promise of the openPush() under way
    polling: false,
    sessions: [],
    starting: [], // the starting sessions, in the shape startingSession() gives them
    startingShown: null, // what is known of the starting session on screen, see shownStarting()
    startsMade: {}, // the starts this page made: the id to the directory asked for and the warning
    moved: {}, // an earlier sid to the sid its session went on under
    held: null, // {sid, polls}: the terminal held while its session changes sid
    handOver: null, // the earlier sid whose terminal closes without giving the session size up
    sid: null,
    view: "decisions", // decisions | control
    fine: false, // whether the last render saw a fine pointer
    shown: { decisions: true, control: false, rail: false, switcher: false }, // what render() chose to show
    terminalClosed: false, // the user closed the Control view of the side-by-side layout
    railShown: "", // what the rail in its place shows of the session's state
    parts: null, // which parts of the page surround the terminal, set by render()
    compact: false, // whether the Control view is the compact one
    barViewsShown: "", // what the bar's view switch shows now
    barShown: "", // what the marks and counts of the bar's title show now
    pageOpen: false, // whether the sessions page is open
    stateBrief: null, // what the bar says instead of the terminal's state, if anything
    menuOpen: false, // whether the bar's session menu is open
    keyboard: null, // what PageLayout.nextKeyboard() returned last, see updateKeyboard()
    viewportSeen: null, // the {width, height} updateKeyboard() saw last
    viewportSettling: null, // the timer pending while those are still changing
    low: false, // whether the keyboard leaves too little for the bar
    squeezed: false, // whether the keyboard leaves room only for the part being typed in
    messageFocused: false, // whether that part is the message box, see updateKeyboard()
    controlSid: null,
    controlState: null,
    terminal: null,
    touch: null, // the finger dragging over the terminal
    terminalButtonHeld: false, // a mouse button pressed on the scaled terminal is still down
    terminalEnded: null, // the sid whose terminal said it ended
    items: [],
    itemsBy: {},
    headerMark: "", // the mark of the header on the page, see updateHeader(); "" for an empty one
    lists: null, // the lists on the page as {sid, columns}, see updateLists(); null without any
    drawnSid: null, // the sid the page was last drawn for
    placeSteps: null, // the steps of rows taken within keepPlace(); null outside of it
    placeRest: { distance: 0, scroll: 0, lists: null }, // what the last correction left, and where
    placeLeft: null, // where the lists were when they went off the page, see leavePlace()
    messageLeft: null, // {sid, text, images}: what was not sent when its Control view went off the page
    folds: Object.create(null), // a view's name to the memory of its folds, see changeFold()
    details: Object.create(null), // viewKey() to {sid, view, askedFor, detail}, see askForDetail()
    detailRequest: null, // {sid, view, askedFor}: the request for a detail that is on its way
    detailsFailed: Object.create(null), // viewKey() to true where one failed since the last poll
    writing: {}, // by SessionFollow.itemKey(), like the next two
    drafts: {},
    editing: {},
    copied: null, // the copy control used last as {sid, key}, while it reads "Copied"
    copyAdvice: null, // the advice to copy an answer as {form, text}, see dropCopyAdvice()
    query: "",
    cursor: null, // the row the keyboard cursor is on, by rowKey()
    itemsFolded: false, // whether the frame of the items is folded, see foldItems()
    folded: {}, // by rowKey(), the items folded to their title line
    doneOpen: false,
    finishedPrsOpen: false,
    confirmArchive: null, // the sid whose archiving asks to be confirmed
    endConfirm: null, // the sid whose End session control asks to be confirmed
    endConfirmTimer: 0,
    endRequests: {}, // the ids whose end request is on its way, or accepted for a starting session
    endError: null, // the last end request that failed, with the sid it was for
    endShown: "", // what the End session control shows now
    endingShown: false, // whether the End session control shows "Ending…"
    start: {
      form: "closed", // "closed" | "shown" | "hidden", which keeps what the form holds
      generation: 0, // counts the openings and closings, so a late reply finds its panel gone
    },
    showEnded: false,
    shownTabs: "",
    listSid: null,
    /* The record of the session list, as updateChildren() keeps it. */
    tabsDrawn: [],
    /* Set once the user folds or unfolds the keyboard shortcuts, which then stay as left. */
    keyHintsChosen: false,
    keyHintsTerminal: null, // whether the shortcuts shown name the one into the terminal
    renderDeferred: false,
    pressed: false, // the mouse is pressed on a control, see SessionFollow.pressed()
    lastNotices: null,
    needed: null, // the window width the side-by-side layout needs
    arrangement: "phone", // desk | narrow | phone, see PageLayout.arrangement()
    sideBySide: false, // both views of the session are shown
    measures: null, // the page's measures behind `needed`, see PageLayout.sideBySideWidth()
    sessionsWidth: null, // the sessions list's width on screen, null where there is no list
    decisionsWidth: null, // the Decisions half's width beside the Control view or its rail, else null
    adjustment: null, // the change of a handle's width going on, see startAdjustment()
    terminalFocused: false, // the focus is in the terminal
  };

  /* ---------- the server and the browser's storage ---------- */

  /* The address of something the server serves. It is relative, so the page also works below a
     path prefix. */
  function serverAddress(path) {
    return path;
  }

  function request(path, options) {
    return fetch(serverAddress(path), options);
  }

  function terminalUrl(sid) {
    return (
      (location.protocol === "https:" ? "wss://" : "ws://") +
      location.host +
      location.pathname.replace(/[^/]*$/, "") +
      serverAddress("api/" + sessionPath(sid) + "/terminal")
    );
  }

  /* A browser may refuse storage altogether; that reads as nothing stored. */
  function storedValue(key) {
    try {
      return window.localStorage.getItem(key);
    } catch (e) {
      return null;
    }
  }

  function storeValue(key, value) {
    try {
      if (value === null) window.localStorage.removeItem(key);
      else window.localStorage.setItem(key, value);
    } catch (e) {}
  }

  /* Ahead of everything that reads a stored value. */
  StorageCarryOver.carryOver(storedValue, storeValue);

  function $(id) {
    return document.getElementById(id);
  }

  function h(tag, props) {
    var el = document.createElement(tag);
    var key;
    for (key in props || {}) {
      var v = props[key];
      if (v == null || v === false) continue;
      if (key === "class") el.className = v;
      else if (key === "text") el.textContent = v;
      else if (key.slice(0, 2) === "on") el.addEventListener(key.slice(2), v);
      else el.setAttribute(key, v === true ? "" : v);
    }
    append(el, [].slice.call(arguments, 2));
    return el;
  }

  /* Appends every argument after `el`: a node, a text, an array of them, or nothing. */
  function append(el) {
    [].slice.call(arguments, 1).forEach(function (kid) {
      if (kid == null || kid === false) return;
      if (Array.isArray(kid))
        kid.forEach(function (k) {
          append(el, k);
        });
      else el.append(kid.nodeType ? kid : document.createTextNode(String(kid)));
    });
  }

  function str(v) {
    return NotificationRules.str(v);
  }

  /* Every drawing of the page, on a 16 by 16 grid. A part is the data of a stroked path, or that
     and the class that draws it otherwise. */
  var ICONS = {
    /* The marks of the states, by the shape SessionState.shown() names. */
    dash: ["M3.5 8h9"],
    minus: ["M2.5 8a5.5 5.5 0 1 0 11 0a5.5 5.5 0 1 0-11 0z", "M5.5 8h5"],
    dotted: [["M2.5 8a5.5 5.5 0 1 0 11 0a5.5 5.5 0 1 0-11 0z", "dotted"]],
    diamond: [["M8 1.5L14.5 8 8 14.5 1.5 8z", "solid"]],
    half: [
      "M2.5 8a5.5 5.5 0 1 0 11 0a5.5 5.5 0 1 0-11 0z",
      ["M8 2.5a5.5 5.5 0 0 0 0 11z", "solid"],
    ],
    disc: [["M3 8a5 5 0 1 0 10 0a5 5 0 1 0-10 0z", "solid"]],
    count: ["M2.5 2.5h11v11h-11z"],
    check: ["M2.5 8.5l3.5 3.5 7.5-8"],
    cross: ["M3.5 3.5l9 9M12.5 3.5l-9 9"],
    chevron: ["M5 2.5L11 8l-6 5.5"],
    /* The trouble signs, by their tone. */
    "trouble-bad": [
      ["M8 1.5l7 12.5H1z", "solid"],
      ["M8 6.5v3", "knockout"],
      ["M8 11.6v.8", "knockout"],
    ],
    "trouble-warn": [
      "M8 2.5l6 10.5H2z",
      "M8 6.5v2.5",
      ["M7.1 11.2a.9.9 0 1 0 1.8 0a.9.9 0 1 0-1.8 0z", "solid"],
    ],
    /* The icons of controls. */
    plus: ["M8 3v10M3 8h10"],
    fold: ["M6 4l4 4-4 4"],
    copy: ["M5.5 5.5h8v8h-8z", "M3.5 10.5h-1v-8h8v1"],
    close: ["M4 4l8 8M12 4l-8 8"],
    folder: ["M2 4h4l1.5 1.5H14V12.5H2z"],
    "terminal-open": ["M1.5 2.5h13v11h-13z", "M9.5 2.5v11M7 6L4.5 8 7 10"],
    "terminal-close": ["M1.5 2.5h13v11h-13z", ["M9 2.5h5.5v11H9z", "solid"]],
    ring: ["M2.5 8a5.5 5.5 0 1 0 11 0a5.5 5.5 0 1 0-11 0z"],
    image: [
      "M2 3h12v10H2z",
      "M4.5 6.5a1 1 0 1 0 2 0a1 1 0 1 0-2 0z",
      "M2.5 11.5l3.5-3 2.5 2 2-1.5 3 2.5",
    ],
    more: [
      ["M1.7 8a1.3 1.3 0 1 0 2.6 0a1.3 1.3 0 1 0-2.6 0z", "solid"],
      ["M6.7 8a1.3 1.3 0 1 0 2.6 0a1.3 1.3 0 1 0-2.6 0z", "solid"],
      ["M11.7 8a1.3 1.3 0 1 0 2.6 0a1.3 1.3 0 1 0-2.6 0z", "solid"],
    ],
  };

  var SVG = "http://www.w3.org/2000/svg";

  /* The drawing of `name`, for the eye alone: what holds it says what it means. */
  function icon(name) {
    var svg = document.createElementNS(SVG, "svg");
    svg.setAttribute("class", "icon");
    svg.setAttribute("viewBox", "0 0 16 16");
    svg.setAttribute("aria-hidden", "true");
    svg.setAttribute("focusable", "false");
    ICONS[name].forEach(function (part) {
      var drawn = [].concat(part);
      var path = document.createElementNS(SVG, "path");
      path.setAttribute("d", drawn[0]);
      if (drawn[1]) path.setAttribute("class", drawn[1]);
      svg.append(path);
    });
    return svg;
  }

  /* The character that marks a warning in a chip of a view. */
  var WARN_CHARACTER = "!";

  /* What stands for the mark `character` of a chip: the warn sign for a warning, as everywhere on the
     page, else the character itself. */
  function chipSign(character) {
    if (character === WARN_CHARACTER) return signBeside("warn");
    return h("span", { "aria-hidden": "true", text: character });
  }

  function safeUrl(v) {
    return typeof v === "string" && v.indexOf("https://") === 0 ? v : null;
  }

  function link(url, label) {
    var safe = safeUrl(url);
    return safe ? outsideLink(safe, label || "Open") : null;
  }

  /* `href` is known to be a web address. */
  function outsideLink(href, label, id) {
    return h("a", {
      id: id,
      href: href,
      target: "_blank",
      rel: "noopener noreferrer",
      text: label,
    });
  }

  // What the link of an item is called: the name the session gave it, else
  // the pull request or the site it leads to.
  function linkName(item) {
    var site = /^https:\/\/([^\/?#]+)/.exec(str(item.url)) || [];
    return str(item.linkLabel) || ItemRules.pullRef(item) || str(site[1]);
  }

  function ago(iso) {
    var t = Date.parse(iso);
    if (isNaN(t)) return "";
    var min = Math.max(0, Math.round((Date.now() - t) / 60000));
    if (min < 1) return "just now";
    if (min < 60) return min + " min ago";
    var hrs = Math.round(min / 60);
    if (hrs < 24) return hrs + " h ago";
    return Math.round(hrs / 24) + " d ago";
  }

  function user(item) {
    return item.user && typeof item.user === "object" ? item.user : {};
  }

  function isOpen(item) {
    return NotificationRules.isOpen(item);
  }

  function setNote(text) {
    var note = $("note");
    if (note.textContent === (text || "")) return;
    keepPlace(function () {
      note.replaceChildren();
      if (text) append(note, noticeContent("warn", text));
      note.hidden = !text;
    });
  }

  /* ---------- data ---------- */

  /* #<sid> is the Decisions view and #<sid>/control the Control view; an encoded sid holds no
     "/", and any other suffix means the Decisions view. #starting:<name> is a starting session. */
  function hashTarget() {
    var raw = location.hash.replace(/^#/, "");
    if (raw.indexOf(STARTING) === 0)
      return {
        sid: STARTING + decodeURIComponent(raw.slice(STARTING.length)),
        view: "control",
      };
    var slash = raw.indexOf("/");
    return {
      sid: decodeURIComponent(slash < 0 ? raw : raw.slice(0, slash)),
      view: slash >= 0 && raw.slice(slash + 1) === "control" ? "control" : "decisions",
    };
  }

  function showFragment(sid, view) {
    var name = startingName(sid);
    var fragment =
      name === null
        ? encodeURIComponent(sid) + (view === "control" ? "/control" : "")
        : STARTING + encodeURIComponent(name);
    try {
      history.replaceState(null, "", "#" + fragment);
    } catch (e) {}
  }

  /* The name of the starting session with this id, or null for the sid of a session. */
  function startingName(id) {
    return id.indexOf(STARTING) === 0 ? id.slice(STARTING.length) : null;
  }

  /* A starting session in the shape the Control view takes a session in. It has no board, so it
     is kept out of S.sessions. */
  function startingSession(entry) {
    var name = str(entry.name);
    return {
      id: STARTING + name,
      displayedTitle: name,
      starting: true,
      live: true,
      controllable: true,
      directory: str(entry.directory),
    };
  }

  /* What the page keeps of a starting session from when it is selected until it is left.
     `ended`: null, or `{exitCode}` once it ended. `over`: null while its terminal may be connected
     again, else the terminal state that says why not, see terminalState(). `asking`: its name is
     being looked up. */
  function shownStarting(id) {
    return {
      session: sessionOf(id) || startingSession({ name: startingName(id) }),
      ended: null,
      over: null,
      asking: false,
    };
  }

  function startingListed(id) {
    return S.starting.some(function (s) {
      return s.id === id;
    });
  }

  /* The starting sessions of the board, and the one on screen after it left the board. */
  function startingSessions() {
    var shown = S.startingShown;
    return !shown || startingListed(shown.session.id)
      ? S.starting
      : S.starting.concat(shown.session);
  }

  function startingOver(id) {
    var shown = S.startingShown;
    return shown && shown.session.id === id ? shown.over : null;
  }

  /* The session or the starting session with this id. */
  function sessionOf(id) {
    return S.sessions.concat(startingSessions()).filter(function (s) {
      return s.id === id;
    })[0];
  }

  /* Where the board server's API has the terminal and the ending of a session. */
  function sessionPath(id) {
    var name = startingName(id);
    return name === null
      ? "sessions/" + encodeURIComponent(id)
      : "start/" + encodeURIComponent(name);
  }

  /* Maps a sid to "control"; a session without an entry opens in the Decisions view. A starting
     session has only the Control view and gets no entry. */
  function rememberedViews() {
    try {
      var views = JSON.parse(storedValue(VIEWS_KEY));
      return views && typeof views === "object" && !Array.isArray(views) ? views : {};
    } catch (e) {
      return {};
    }
  }

  function storeViews(views) {
    storeValue(VIEWS_KEY, Object.keys(views).length ? JSON.stringify(views) : null);
  }

  function rememberedView(sid) {
    if (startingName(sid) !== null) return "control";
    return rememberedViews()[sid] === "control" ? "control" : "decisions";
  }

  function rememberView(sid, view) {
    if (rememberedView(sid) === view) return;
    var views = rememberedViews();
    if (view === "control") views[sid] = "control";
    else delete views[sid];
    storeViews(views);
  }

  function forgetViewsOfOtherSessions() {
    var views = rememberedViews();
    var known = S.sessions.map(function (s) {
      return s.id;
    });
    var gone = Object.keys(views).filter(function (sid) {
      return known.indexOf(sid) < 0;
    });
    if (!gone.length) return;
    gone.forEach(function (sid) {
      delete views[sid];
    });
    storeViews(views);
  }

  /* The list holds the sessions whose Claude Code is running now, whatever state they last
     reported. */
  function isEnded(session) {
    return NotificationRules.isEnded(session);
  }

  function onBoard(session) {
    return NotificationRules.onBoard(session);
  }

  function displayedTitle(session) {
    return NotificationRules.displayedTitle(session);
  }

  /* Sessions that left the list when they ended and can be brought back; archived ones stay gone. */
  function endedSessions() {
    return S.sessions.filter(function (s) {
      return s.id !== S.sid && !s.archived && isEnded(s);
    });
  }

  function visibleSessions() {
    return S.sessions.filter(function (s) {
      return s.id === S.sid || onBoard(s) || (S.showEnded && !s.archived);
    });
  }

  /* Every session with a row, in the order of the rows. */
  function tabbedSessions() {
    return visibleSessions().concat(startingSessions());
  }

  /* Which sessions have a row and the state of each, which time alone can change. */
  function tabStates() {
    return tabbedSessions()
      .map(function (s) {
        return s.id + "=" + sessionShown(s).state;
      })
      .join(" ");
  }

  function currentSession() {
    return sessionOf(S.sid);
  }

  /* The address wins and its view is remembered; without a session in it, the one on screen
     stays, else the first one opens in the view remembered for it. A starting session in the
     address is shown even when the board does not list it: followStarting() finds out what became
     of it. */
  function chooseSession() {
    var wanted = hashTarget();
    if (startingName(wanted.sid)) {
      selectSession(wanted.sid, "control");
      return;
    }
    var match = sessionOf(wanted.sid);
    if (match) {
      rememberView(match.id, wanted.view);
      selectSession(match.id, wanted.view);
      return;
    }
    match = currentSession();
    if (match && !match.archived) {
      selectSession(match.id, S.view);
      return;
    }
    match = S.sessions.filter(onBoard)[0];
    if (!match) {
      selectSession(null, "decisions");
      return;
    }
    var view = rememberedView(match.id);
    showFragment(match.id, view);
    selectSession(match.id, view);
  }

  function selectSession(sid, view) {
    S.view = view;
    if (sid === S.sid) return;
    S.startingShown = sid && startingName(sid) ? shownStarting(sid) : null;
    S.sid = sid;
    S.items = S.itemsBy[sid] || [];
    S.cursor = null;
    S.doneOpen = false;
    S.finishedPrsOpen = false;
    S.confirmArchive = null;
  }

  /* Takes the session on screen to its new sid after /clear or a resume, or holds its terminal
     while the session is between the old sid's end and the new one's start. */
  function followSession(fromPoll) {
    var address = hashTarget();
    var sid = address.sid || S.sid;
    if (!sid) return;
    var view = address.sid ? address.view : S.view;
    var terminal = S.terminal && S.terminal.sid === sid ? S.terminal : null;
    var heldPolls = S.held && S.held.sid === sid ? S.held.polls : 0;
    var decision = SessionFollow.decide({
      sid: sid,
      view: view,
      sessions: S.sessions,
      moved: S.moved,
      terminalShown:
        (!!terminal && S.controlSid === sid && S.controlState === "live") ||
        (address.sid === sid && address.view === "control"),
      connectionOpen: !!terminal && terminal.connected,
      endedByConnection: S.terminalEnded === sid,
      heldPolls: heldPolls,
    });
    if (decision.action === "hold") {
      if (fromPoll) S.held = { sid: sid, polls: heldPolls + 1 };
      return;
    }
    S.held = null;
    if (decision.action !== "follow") return;
    var views = rememberedViews();
    if (Object.prototype.hasOwnProperty.call(views, sid)) {
      views[decision.sid] = views[sid];
      delete views[sid];
      storeViews(views);
    }
    handOverSession(sid, decision.sid, decision.view);
  }

  /* Puts `to` on screen in the place of `from`, the id the same session host had until now: the
     address follows, and the terminal of `from` closes without giving the session size up. */
  function handOverSession(from, to, view) {
    if (hashTarget().sid === from) showFragment(to, view);
    if (S.terminal && S.terminal.sid === from) S.handOver = from;
    if (S.messageLeft && S.messageLeft.sid === from) S.messageLeft.sid = to;
    selectSession(to, view);
  }

  /* Decides what becomes of the starting session on screen. `lookup` is what the board server
     just answered about its name, null when it was not asked. */
  function followStarting(lookup) {
    var shown = S.startingShown;
    if (!shown) return;
    var id = shown.session.id;
    var name = startingName(id);
    var decision = SessionStarting.decide({
      listed: startingListed(id),
      lookup: lookup && { sid: lookup.sid, running: lookup.running },
      sidLive:
        !!lookup &&
        S.sessions.some(function (s) {
          return s.id === lookup.sid && s.live;
        }),
      connection: startingConnection(id),
      ended: shown.ended,
    });
    if (decision.action === "ask") {
      lookUpStarting(shown);
    } else if (decision.action === "follow") {
      var made = S.startsMade[id];
      rememberView(decision.sid, "control");
      handOverSession(id, decision.sid, "control");
      requestRender();
      noteStarted(
        name,
        made ? made.asked : shown.session.directory,
        lookup.directory,
        made ? made.warning : "",
      );
    } else if (decision.action === "ended") {
      shown.ended = { exitCode: decision.exitCode };
      var ended = "ended before it registered";
      var known = decision.exitCode !== null;
      showStartingOver(shown, {
        line: name + " " + ended + (known ? " (exit status " + decision.exitCode + ")" : ""),
        brief: ended + (known ? " (" + decision.exitCode + ")" : ""),
      });
    } else if (decision.action === "forgotten") {
      showStartingOver(shown, {
        line:
          "the board server no longer knows " +
          name +
          "; it may still run: agent-board list shows it, agent-board attach " +
          name +
          " joins it, agent-board kill " +
          name +
          " ends it",
        brief: "no longer known; see the menu",
      });
    } else {
      showStartingOver(shown, null);
      resumeStartingTerminal(id);
    }
  }

  /* A failed lookup decides nothing: the next poll asks again. */
  function lookUpStarting(shown) {
    if (shown.asking) return;
    shown.asking = true;
    getJson("start/" + encodeURIComponent(startingName(shown.session.id)))
      .then(
        function (found) {
          return {
            sid: str(found.sid) || null,
            running: found.running !== false,
            directory: str(found.directory),
          };
        },
        function () {
          return null;
        },
      )
      .then(function (lookup) {
        shown.asking = false;
        if (lookup && S.startingShown === shown) followStarting(lookup);
      });
  }

  function showStartingOver(shown, over) {
    if ((shown.over && shown.over.line) === (over && over.line)) return;
    shown.over = over;
    var t = S.terminal;
    if (t && t.sid === shown.session.id) showTerminalState(t, terminalState(t));
    requestRender();
  }

  /* Without a view the one remembered for the session applies. */
  function openSession(sid, view) {
    hideStartForm();
    if (view) rememberView(sid, view);
    var shown = view || rememberedView(sid);
    showFragment(sid, shown);
    selectSession(sid, shown);
    /* Another session or view leaves the session menu and a pending confirmation behind. */
    showControlMenu(false);
    confirmEnd(null);
    render();
    closeSessionsPage();
  }

  /* Whether the session on screen has its terminal beside the Decisions view, open or closed. */
  function hasBesideTerminal() {
    return S.shown.decisions && (S.shown.control || S.shown.rail) && controlLive();
  }

  /* Gives the keyboard to the terminal beside the Decisions view, which opens if it is closed;
     false when there is none there. */
  function focusBesideTerminal() {
    if (!hasBesideTerminal()) return false;
    if (S.shown.rail) closeControlView(false);
    if (!S.terminal) return false;
    S.terminal.term.focus();
    return true;
  }

  function readTerminalClosed() {
    S.terminalClosed = PageLayout.readTerminalClosed(storedValue(TERMINAL_KEY));
  }

  /* Closes or opens the Control view of the side-by-side layout, for every session. */
  function closeControlView(closed) {
    S.terminalClosed = closed;
    storeValue(TERMINAL_KEY, closed ? "closed" : null);
    render();
  }

  /* The Control view of the session a mirrored item's row was drawn from. Beside the Decisions
     view the terminal is in view already, so opening it means going there. */
  function openControlOf(rowEl) {
    if (placeOf(rowEl).missing === "session") {
      setNote(SESSION_GONE);
      return;
    }
    openSession(rowEl.getAttribute("data-session"), "control");
    focusBesideTerminal();
  }

  /* The session a notification was about, which may have a new sid since. */
  function openNotified(notice) {
    var session =
      sessionOf(notice.sid) ||
      sessionOf(SessionFollow.target(notice.sid, S.sessions, S.moved));
    if (!session) {
      setNote(SESSION_GONE);
      return;
    }
    S.itemsFolded = false;
    needsYou(session)
      .concat(MirroredItems.open(session, isEnded(session)))
      .forEach(function (item) {
        delete S.folded[SessionFollow.itemKey(session.id, item.id)];
      });
    /* A session that cannot be controlled has no Control view to go to. */
    openSession(session.id, controlState(session) === "live" ? notice.view : null);
  }

  function stepSession(delta) {
    var list = tabbedSessions();
    if (list.length < 2) return;
    var at = list
      .map(function (s) {
        return s.id;
      })
      .indexOf(S.sid);
    openSession(list[(at + delta + list.length) % list.length].id);
  }

  function postJson(path, body) {
    return request("api/" + path, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
  }

  /* `settle` is handed to refresh(). */
  function send(path, body, settle) {
    return postJson(path, body).then(function (response) {
      if (response.ok) return refresh(settle);
      return response
        .json()
        .catch(function () {
          return null;
        })
        .then(function (body) {
          var refusal = new Error("HTTP " + response.status);
          refusal.status = response.status;
          refusal.sentence = str(body && body.error);
          throw refusal;
        });
    });
  }

  /* Unlike send, this keeps the status and the JSON body of a refusal; it rejects only when
     the board cannot be reached. */
  function sendForReply(path, body) {
    return postJson(path, body).then(function (response) {
      return response.text().then(function (text) {
        var parsed = null;
        try {
          parsed = JSON.parse(text);
        } catch (e) {}
        return { ok: response.ok, status: response.status, body: parsed };
      });
    });
  }

  /* Writes what the user asks of a row's item. `saved`, if given, is run once it is written. */
  function save(rowEl, patch, saved) {
    /* Where the row says why it was not: beside the button pressed, or at the answer field. */
    var at = patch.close || patch.sendAgain ? ".unsaved.beside" : ".unsaved";
    var place = placeOf(rowEl);
    if (place.missing) {
      showGone(rowEl, place.missing, at);
      return;
    }
    var sid = rowEl.getAttribute("data-session");
    var key = rowKey(rowEl);
    if (S.writing[key]) return;
    S.writing[key] = true;
    /* An item that is answered is shown open. */
    delete S.folded[key];
    requestRender();
    send("sessions/" + sid + "/items/" + place.item.id + "/user", patch, function () {
      delete S.writing[key];
      setNote("");
      if (saved) saved();
    }).catch(function (error) {
      keepPlace(function () {
        delete S.writing[key];
        requestRender();
        var row = rowNow(rowEl);
        if (error.status === 404) showGone(row, "session or item", at);
        else
          showUnsaved(
            row,
            (error.status === 409 && error.sentence) ||
              "That change was not saved. Try again.",
            at,
          );
      });
    });
  }

  /* The row on the page for the item of `rowEl`, which a redraw may have replaced. */
  function rowNow(rowEl) {
    var row = $(rowEl.id);
    return row && rowKey(row) === rowKey(rowEl) ? row : rowEl;
  }

  /* `what` the board no longer has. The redraw that waits for the focus to leave the answer's form
     takes the row away, and with it what was typed. */
  function showGone(rowEl, what, at) {
    var form = rowEl.querySelector(".answer");
    var typing =
      !!form &&
      form.contains(document.activeElement) &&
      !!form.querySelector("input").value.trim();
    var text =
      "Not saved: this " +
      what +
      " is no longer on the board." +
      (typing ? " Copy your text before you leave this field." : "");
    showUnsaved(rowEl, text, at);
    if (typing) S.copyAdvice = { form: form, text: text };
  }

  /* Takes the advice to copy an answer away once its field is left, or gone with its session. */
  function dropCopyAdvice() {
    var advice = S.copyAdvice;
    if (!advice || advice.form.contains(document.activeElement)) return;
    S.copyAdvice = null;
    advice.form.querySelector(".unsaved").hidden = true;
    if ($("note").textContent === advice.text) setNote("");
  }

  /* Says why a change was not saved, also in the row's line `at` where it has one, since the
     note may be out of sight. The browser ticks a checkbox before anything is written, and where
     no draw replaces the row the tick would stay. */
  function showUnsaved(rowEl, text, at) {
    keepPlace(function () {
      setNote(text);
      var line = rowEl.querySelector(at);
      if (line) {
        line.textContent = text;
        line.hidden = false;
      }
    });
    var checkbox = rowEl.querySelector('input[type="checkbox"]');
    if (checkbox) checkbox.checked = checkbox.defaultChecked;
  }

  /* `navigator.clipboard` exists only on secure origins, and the board is also opened over
     plain HTTP on a local network; selecting text in a hidden field and copying it works
     there. */
  function copyBySelection(text) {
    var focused = document.activeElement;
    var field = h("textarea", {
      class: "clipboard-buffer",
      readonly: true,
      "aria-hidden": "true",
      tabindex: "-1",
      text: text,
    });
    document.body.append(field);
    field.select();
    field.setSelectionRange(0, text.length);
    var copied = false;
    try {
      copied = document.execCommand("copy");
    } finally {
      /* Before the field goes, so that the focus event says where the focus comes from. */
      if (focused && focused.focus) focused.focus({ preventScroll: true });
      field.remove();
    }
    if (!copied) throw new Error("copy command refused");
  }

  function copyText(text) {
    var written =
      navigator.clipboard && navigator.clipboard.writeText
        ? navigator.clipboard.writeText(text)
        : Promise.reject(new Error("no clipboard API"));
    return written.catch(function () {
      copyBySelection(text);
    });
  }

  /* Only the control copied last reads "Copied"; null for none. */
  function showCopied(copied) {
    S.copied = copied;
    if (!S.lists) return;
    keepPlace(function () {
      rowsBelow(S.lists.columns, true).forEach(function (row) {
        if (row.item) writeCopyLabels(row.item);
      });
    });
  }

  /* Copies what one copy control of a row stands for. */
  function copyControl(rowEl, control, failure) {
    var copied = { sid: rowEl.getAttribute("data-session"), key: control.key };
    copyText(control.text)
      .then(function () {
        keepPlace(function () {
          setNote("");
          showCopied(copied);
        });
        setTimeout(function () {
          if (S.copied === copied) showCopied(null);
        }, COPIED_MS);
      })
      .catch(function () {
        setNote(failure);
      });
  }

  function archive(session) {
    send("sessions/" + session.id + "/archived", { archived: true })
      .then(function () {
        S.sid = null;
        chooseSession();
        requestRender();
      })
      .catch(function () {
        setNote("Could not archive this session. Try again.");
      });
  }

  /* ---------- search ---------- */

  function searchTerms() {
    return S.query.toLowerCase().split(/\s+/).filter(Boolean);
  }

  /* Whether every term of the search is in `text`, which is in lower case. */
  function found(text) {
    return ItemRules.found(text, searchTerms());
  }

  function matches(item) {
    return found(ItemRules.searchText(item));
  }

  function setQuery(text) {
    S.query = text;
    searchInput.value = text;
    render();
  }

  /* The one search field. It stands in the frame of the items and goes with its text from one
     session's frame to the next. */
  var searchInput = h("input", {
    type: "search",
    class: "field",
    id: "q",
    placeholder: "Search items",
    "aria-label": "Search items",
    autocomplete: "off",
    spellcheck: "false",
    oninput: function (e) {
      S.query = e.target.value;
      render();
    },
  });

  function searchTools() {
    return h(
      "div",
      { class: "view-tools" },
      h("div", { class: "search" }, searchInput, h("kbd", { "aria-hidden": "true", text: "/" })),
    );
  }

  /* ---------- rendering ---------- */

  function isTextField(el) {
    return (
      !!el &&
      (el.tagName === "TEXTAREA" || (el.tagName === "INPUT" && el.type === "text"))
    );
  }

  /* The button of an answer's form counts: a redraw between the press and the click could take
     the form away with what was typed in it. */
  function typingInApp() {
    var a = document.activeElement;
    return !!a && $("app").contains(a) && (isTextField(a) || !!a.closest("form.answer"));
  }

  function requestRender() {
    if (document.hidden || typingInApp() || S.pressed) {
      S.renderDeferred = true;
      if (!S.pressed) drawTakenBack();
      return;
    }
    render();
  }

  /* The part or row of `list` with this key, or undefined. */
  function withKey(list, key) {
    return list.filter(function (child) {
      return child.key === key;
    })[0];
  }

  /* The part "Needs you" of `columns`, which are those on the page or those wanted there, or
     undefined. */
  function queueIn(columns) {
    return withKey(withKey(columns[1].children, "items").children, "queue");
  }

  /* While the redraw waits, draws anew only the rows whose tick the session has taken back: such
     a row would go on saying that Claude has seen what it asks for again. The row of an action
     has no text field, so nothing typed is lost with it, and its focus goes to the new row. */
  function drawTakenBack() {
    if (!S.lists || S.lists.sid !== S.sid) return;
    var part = queueIn(S.lists.columns);
    if (!part) return;
    var stale = part.children.filter(function (row) {
      return ItemRules.tickTakenBack(row.item, itemAt(row.el));
    });
    if (!stale.length) return;
    var queue = queueIn(wantedParts());
    var wanted = queue ? queue.children : [];
    keepPlace(function () {
      var memo = rememberFocus();
      var update = updateChildren(
        part.list,
        part.children,
        part.children.map(function (row) {
          return (stale.indexOf(row) >= 0 && withKey(wanted, row.key)) || row;
        }),
      );
      part.children = update.drawn;
      part.children.forEach(function (row) {
        writeCopyLabels(row.item);
        writeFold(row.el);
      });
      restoreFocus(memo);
      return update.steps;
    });
  }

  /* The timer lets the focus reach the next field, and the click that follows a release its
     control, before the redraw. */
  function drawDeferredSoon() {
    setTimeout(function () {
      if (S.renderDeferred) requestRender();
    }, 0);
  }

  function followPress(e) {
    var before = S.pressed;
    S.pressed = SessionFollow.pressed(before, {
      type: e.type,
      button: e.button,
      buttons: e.buttons,
      onControl:
        e.target instanceof Element &&
        !!e.target.closest("button, a, input, textarea, select, label, summary"),
    });
    if (before && !S.pressed) drawDeferredSoon();
  }

  function rememberFocus() {
    var a = document.activeElement;
    var kept = ["app", "tabs", "phone-bar"].some(function (id) {
      return $(id).contains(a);
    });
    if (!a || !(kept || a === startButton)) return null;
    var row = a.closest("[data-item]");
    return {
      el: a,
      id: a.id,
      row: row ? row.id : null,
      item: row ? rowKey(row) : null,
    };
  }

  function restoreFocus(memo) {
    if (!memo || document.activeElement === memo.el) return;
    var id = SessionFollow.focusAfter(memo, function (id) {
      var el = $(id);
      var row = el && rowOf(el);
      return el && { item: row ? rowKey(row) : null, disabled: !!el.disabled };
    });
    if (id) $(id).focus({ preventScroll: true });
  }

  function blank() {
    return h.apply(
      null,
      ["div", { class: "blank" }].concat([].slice.call(arguments)),
    );
  }

  /* The rows below `parts`, from top to bottom: with `all` also those in a folded or closed one. */
  function rowsBelow(parts, all) {
    return parts.reduce(function (rows, part) {
      if (!all && (part.el.hidden || part.el.open === false)) return rows;
      if (part.children) return rows.concat(rowsBelow(part.children, all));
      return part.isRow ? rows.concat(part) : rows;
    }, []);
  }

  /* The rows of both columns that are on the page to be seen. */
  function shownRows() {
    return S.lists ? rowsBelow(S.lists.columns, false) : [];
  }

  /* What scrolls a column of the workspace, as the page now stands: on a wide desk the column
     itself, the document otherwise. */
  function scrollerOf(column) {
    return wrap().getAttribute("data-arrangement") === "desk"
      ? column
      : document.scrollingElement;
  }

  function decisionsScroller() {
    return scrollerOf($("main-scroll"));
  }

  /* The part of the window the lists are seen in: that of what scrolls them, below the bar where
     that sticks to its top. */
  function areaSeen() {
    var column = $("main-scroll");
    if (decisionsScroller() === column) {
      var box = column.getBoundingClientRect();
      return { top: box.top, bottom: box.bottom };
    }
    return {
      top: barStands() ? $("phone-bar").getBoundingClientRect().bottom : 0,
      bottom: document.documentElement.clientHeight,
    };
  }

  /* Runs `change`, which may change the height of anything on the page, and keeps what is on
     screen where it was. Browsers with scroll anchoring mostly do so themselves; the correction
     makes up for what is left, which is all of it in a browser without. `change` gives the steps
     it applied to rows, if any. Within another call it only runs, and the outer call corrects
     once for everything. */
  function keepPlace(change) {
    if (S.placeSteps) {
      noteSteps(change());
      return;
    }
    var lists = S.lists;
    var scroll = decisionsScroller().scrollTop;
    var area = areaSeen();
    var before = shownRows().map(function (row) {
      var box = row.el.getBoundingClientRect();
      return { key: row.key, top: box.top, bottom: box.bottom };
    });
    var steps = (S.placeSteps = []);
    try {
      noteSteps(change());
    } finally {
      S.placeSteps = null;
    }
    if (lists && S.lists === lists) correctPlace(before, area, scroll, steps);
    else if (lists && !S.lists) leavePlace(lists.sid, before, area, scroll);
  }

  /* Remembers what was looked at in lists that are off the page now, for returnToPlace(). */
  function leavePlace(sid, before, area, scroll) {
    var key = scroll > 0 ? ListUpdate.lookedAt(before, area, []) : null;
    S.placeLeft =
      key === null
        ? null
        : {
            sid: sid,
            key: key,
            offset:
              before.filter(function (row) {
                return row.key === key;
              })[0].top - area.top,
          };
  }

  /* Scrolls lists that are on the page again to where they were left; says whether it could. */
  function returnToPlace() {
    var left = S.placeLeft;
    S.placeLeft = null;
    if (!left || left.sid !== S.sid) return false;
    var row = shownRows().filter(function (shown) {
      return shown.key === left.key;
    })[0];
    if (!row) return false;
    decisionsScroller().scrollBy({
      top: row.el.getBoundingClientRect().top - areaSeen().top - left.offset,
      behavior: "instant",
    });
    return true;
  }

  function noteSteps(steps) {
    if (steps) S.placeSteps.push.apply(S.placeSteps, steps);
  }

  /* `before` are the rows that were shown, `area` the part of the window they were seen in and
     `scroll` the scroll position, all from before the change that took `steps`. */
  function correctPlace(before, area, scroll, steps) {
    var elements = Object.create(null);
    shownRows().forEach(function (row) {
      elements[row.key] = row.el;
    });
    var still = before.filter(function (row) {
      return elements[row.key];
    });
    var key = ListUpdate.lookedAt(still, area, steps);
    if (key === null) return;
    var last = S.placeRest;
    var correction = ListUpdate.correction({
      before: still.filter(function (row) {
        return row.key === key;
      })[0].top,
      after: elements[key].getBoundingClientRect().top,
      scroll: scroll,
      rest: last.lists === S.lists && last.scroll === scroll ? last.distance : 0,
    });
    var rest = correction.rest;
    var scroller = decisionsScroller();
    if (correction.distance) {
      var from = scroller.scrollTop;
      scroller.scrollBy({ top: correction.distance, behavior: "instant" });
      rest = ListUpdate.restAfter(correction.distance, scroller.scrollTop - from);
    }
    S.placeRest = { distance: rest, scroll: scroller.scrollTop, lists: S.lists };
  }

  /* The Decisions view starts at its top when another session comes on screen, and lists that are
     shown again after they were not go back to where they were. */
  function startAtTop(listsBefore) {
    var arrived = S.drawnSid !== S.sid;
    var shownAgain = !!S.lists && S.lists !== listsBefore;
    S.drawnSid = S.sid;
    if (arrived) S.placeLeft = null;
    if (arrived || (shownAgain && !returnToPlace()))
      decisionsScroller().scrollTo({ top: 0, behavior: "instant" });
  }

  /* The list of sessions keeps its scroll across a render. The scroll is put back once the page
     is complete, and the list moves only to show the row of a newly selected session. */
  function render() {
    draw(keepPlace);
  }

  /* `run` calls the change it is given, which draws the page. */
  function draw(run) {
    var list = $("tabs");
    var top = list.scrollTop;
    var lists = S.lists;
    run(renderPage);
    startAtTop(lists);
    list.scrollTop = top;
    fitSessionList();
    revealNewCurrentTab();
  }

  /* Everything the page shows is brought up to date before anything is measured, so no layout ever
     sees the page without its header or its lists. The Control view comes last, because a terminal
     that opens takes its size from the room the measures leave it. Gives the steps applied to
     rows. */
  function renderPage() {
    S.renderDeferred = false;
    var memo = rememberFocus();
    S.shownTabs = tabStates();
    var session = S.phase === "ready" ? currentSession() : null;
    var shown =
      session && !session.unreadable
        ? PageLayout.views({
            wide: S.arrangement === "desk",
            state: controlState(session),
            view: S.view,
            starting: session.starting,
            terminalClosed: S.terminalClosed,
          })
        : { decisions: true, control: false, rail: false, switcher: false };
    S.shown = shown;
    writeAttribute(wrap(), "data-arrangement", S.arrangement);
    writeAttribute(
      wrap(),
      "data-view",
      !shown.control ? "decisions" : shown.decisions ? "both" : "control",
    );
    wrap().toggleAttribute("data-rail", shown.rail);
    /* The rows of the sessions depend on the arrangement written above. */
    renderTabs();
    var listed = !!session && !session.unreadable && shown.decisions;
    applyControlParts();
    updateHeader(session);
    $("main-items").hidden = !listed;
    /* The Control view alone keeps the header. */
    $("app").hidden = !shown.decisions && $("session").hidden;
    var layoutChanged = showSideBySide(shown.decisions && shown.control);
    renderKeyHints();
    var steps = updateApp(session, listed);
    dropCopyAdvice();
    placeByMeasures();
    if (layoutChanged) rescaleTerminalSoon();
    renderRail(shown.rail ? session : null);
    showControl(shown.control ? session : null);
    renderImageButton(shown.control ? session : null);
    renderEndControl(endControlSession());
    renderBar(session);
    restoreFocus(memo);
    return steps;
  }

  /* The Decisions view: the lists of `session`, or what stands in their place. Gives the steps
     applied to rows. */
  function updateApp(session, listed) {
    if (!listed) {
      S.lists = null;
      clearColumns();
      append($("main-views"), emptyPage(session));
      return [];
    }
    if (!S.lists || S.lists.sid !== session.id) {
      clearColumns();
      S.lists = {
        sid: session.id,
        columns: [$("main-views"), $("main-items")].map(function (el) {
          return { el: el, list: el, children: [] };
        }),
      };
    }
    var steps = updateLists();
    markCursor();
    askForDetail();
    return steps;
  }

  /* The session's header stays where it is, and with it the focus in it. */
  function clearColumns() {
    var header = $("session");
    while (header.nextSibling) header.nextSibling.remove();
    $("main-items").replaceChildren();
  }

  /* What the page says when it has no session to show, or null when it has one. */
  function emptyPage(session) {
    if (S.phase === "loading")
      return blank(
        h(
          "p",
          { class: "empty loading" },
          h("span", { class: "mark", "aria-hidden": "true" }, icon("dotted")),
          "Loading sessions…",
        ),
      );
    if (session) return null;
    if (endedSessions().length)
      return blank(
        h("h1", { text: "No open sessions" }),
        h("p", {
          class: "goal",
          text: "Sessions whose Claude Code has ended are hidden. Bring them back with the “ended” button among the sessions.",
        }),
      );
    return blank(
      h("h1", { text: "No sessions on this board yet" }),
      h(
        "p",
        { class: "goal" },
        "Start one with New session, or with ",
        h("code", { text: "agent-board launch" }),
        " in a terminal. Its queue of things you need to do, decide and merge will appear here.",
      ),
    );
  }

  /* Whether the bar heads the page and the sessions are a page it opens; otherwise they are a
     list at the side. */
  function barStands() {
    return wrap().getAttribute("data-arrangement") === "phone";
  }

  /* The list at the side is there also for one session. */
  function tabsWanted() {
    return (
      visibleSessions().length > 0 || startingSessions().length > 0 || endedSessions().length > 0
    );
  }

  function markClass(shown) {
    return "mark mark-" + shown.shape + " " + shown.tone;
  }

  /* The mark of a state, as SessionState.shown() gives it. `worded` says that words beside it say
     the state, so a screen reader is not to hear the mark as well. */
  function stateMark(shown, worded) {
    return h(
      "i",
      {
        class: markClass(shown),
        role: worded ? null : "img",
        title: shown.label,
        "aria-label": worded ? null : shown.label,
        "aria-hidden": worded ? "true" : null,
      },
      icon(shown.shape),
    );
  }

  /* The count of a tab; `isMark` says that it stands for the state too, and `worded` that words
     beside it say that state, which leaves it the number alone to name. */
  function tabCount(shown, isMark, worded) {
    var needs = shown.count + " need you";
    var namesState = isMark && !worded;
    return h("span", {
      class: isMark ? "count count-mark" : "count",
      role: "img",
      title: namesState ? shown.label : "Needs you",
      "aria-label": namesState ? shown.label + ", " + needs : needs,
      text: shown.count,
    });
  }

  function troubleSign(trouble) {
    return h(
      "i",
      {
        class: "trouble " + trouble.tone,
        role: "img",
        title: trouble.text,
        "aria-label": trouble.text,
      },
      icon("trouble-" + trouble.tone),
    );
  }

  /* The trouble sign of `tone` beside words that say the trouble, so for the eye alone. */
  function signBeside(tone) {
    return h(
      "span",
      { class: "trouble " + tone, "aria-hidden": "true" },
      icon("trouble-" + tone),
    );
  }

  function noticeContent(tone, text) {
    return [signBeside(tone), h("span", { text: text })];
  }

  /* A box that says what is wrong, marked by the sign of `tone`. */
  function noticeBox(tone, text, attributes) {
    return h(
      "p",
      Object.assign({ class: tone === "bad" ? "note bad" : "note" }, attributes),
      noticeContent(tone, text),
    );
  }

  /* What the tab of a session or of a starting session shows. */
  function tabContent(session) {
    var shown = sessionShown(session);
    /* The sessions page says the state in words too; the list at the side has its mark alone. */
    var worded = barStands() && shown.label !== "";
    return {
      title: displayedTitle(session),
      shape: shown.shape,
      tone: shown.tone,
      label: shown.label,
      worded: worded,
      since: worded ? shown.since : "",
      count: shown.count,
      trouble: shown.trouble,
      waiting: shown.state === "waiting",
      current: session.id === S.sid,
      starting: !!session.starting,
      ended: isEnded(session),
    };
  }

  /* The state of a tab in words, with since when where that is known. */
  function stateWords(tab) {
    return h(
      "span",
      { class: "tab-state" },
      tab.label,
      ago(tab.since) ? [" · ", timeLabel(tab.since)] : null,
    );
  }

  /* Writes a tab anew into the element it has, which keeps the focus on it. The shape `count` is
     the count itself and stands where the mark does; any other count stands at the end. */
  function writeTab(el, tab) {
    var counted = tab.shape === "count";
    el.className =
      "tab" + (tab.starting ? " starting" : "") + (tab.ended ? " ended" : "");
    el.title = tab.title;
    if (tab.current) el.setAttribute("aria-current", "true");
    else el.removeAttribute("aria-current");
    el.toggleAttribute("data-waiting", tab.waiting);
    el.replaceChildren();
    append(
      el,
      h(
        "span",
        { class: "tab-lead" },
        counted
          ? tabCount(tab, true, tab.worded)
          : tab.shape
            ? stateMark(tab, tab.worded)
            : null,
      ),
      h("span", { class: "tab-title", text: tab.title }),
      tab.worded ? stateWords(tab) : null,
      h(
        "span",
        { class: "tab-end" },
        !counted && tab.count > 0 ? tabCount(tab, false) : null,
        tab.trouble ? troubleSign(tab.trouble) : null,
      ),
    );
  }

  /* The entry of a session in the list, as updateChildren() takes it. */
  function wantedTab(session) {
    var id = session.id;
    var tab = tabContent(session);
    return {
      key: "s:" + id,
      mark: JSON.stringify(tab),
      build: function () {
        var el = h("button", {
          type: "button",
          id: "tab-" + id,
          onclick: function () {
            openSession(id);
          },
        });
        writeTab(el, tab);
        return el;
      },
      rewrite: function (el) {
        writeTab(el, tab);
      },
    };
  }

  function writeEndedToggle(el, ended) {
    el.setAttribute("aria-expanded", S.showEnded ? "true" : "false");
    el.replaceChildren(
      h("span", { text: S.showEnded ? "Hide ended" : ended + " ended" }),
      icon("fold"),
    );
  }

  function wantedEndedToggle(ended) {
    return {
      key: "ended",
      mark: JSON.stringify([ended, S.showEnded]),
      build: function () {
        var el = h("button", {
          class: "tab more",
          type: "button",
          id: "ended-toggle",
          title: "Sessions whose Claude Code has ended",
          onclick: function () {
            S.showEnded = !S.showEnded;
            render();
          },
        });
        writeEndedToggle(el, ended);
        return el;
      },
      rewrite: function (el) {
        writeEndedToggle(el, ended);
      },
    };
  }

  function renderTabs() {
    var wanted = visibleSessions().concat(startingSessions()).map(wantedTab);
    var ended = endedSessions().length;
    if (ended) wanted.push(wantedEndedToggle(ended));
    S.tabsDrawn = updateChildren($("tab-list"), S.tabsDrawn, wanted).drawn;
  }

  /* ---------- what does not fit of the list at the side ---------- */

  function listOverflows() {
    return !barStands() && $("tab-list").offsetHeight > $("tabs").clientHeight;
  }

  /* Folded while the list does not fit with them unfolded, and under the bar, where no list
     stands beside them. */
  function foldKeyHints() {
    var hints = $("key-hints");
    if (S.keyHintsChosen) return;
    if (barStands()) {
      hints.open = false;
      return;
    }
    hints.open = true;
    hints.open = !listOverflows();
  }

  /* The line at the lower edge of the list. It keeps its room for as long as the list overflows,
     also with nothing left below, so that showing and clearing it never moves the rows. */
  function showRowsBelow() {
    var nav = $("tabs");
    var line = $("tabs-more");
    line.hidden = !listOverflows();
    if (line.hidden) {
      nav.style.removeProperty("--more-reserve");
      return;
    }
    var rows = [].slice.call($("tab-list").querySelectorAll(".tab:not(.more)"));
    var edge = nav.getBoundingClientRect().bottom - line.offsetHeight;
    var below = PageLayout.belowEdge(
      rows.map(function (el) {
        var box = el.getBoundingClientRect();
        return { top: box.top, bottom: box.bottom, waiting: el.hasAttribute("data-waiting") };
      }),
      edge,
    );
    writeAttribute(line, "data-below", String(below.rows));
    var mark = JSON.stringify(below);
    if (line.getAttribute("data-mark") !== mark) {
      line.setAttribute("data-mark", mark);
      line.replaceChildren();
      append(
        line,
        h("span", { text: below.rows + " more below" }),
        below.waiting
          ? h(
              "span",
              { class: "tabs-more-waiting" },
              h("span", { class: "count count-mark", text: below.waiting }),
              " waiting for you",
            )
          : null,
      );
    }
    writeProperty(nav, "--more-reserve", line.offsetHeight + "px");
  }

  function scrollListOn() {
    var nav = $("tabs");
    nav.scrollTop += nav.clientHeight - $("tabs-more").offsetHeight;
  }

  function fitSessionList() {
    foldKeyHints();
    showRowsBelow();
  }

  function renderKeyHints() {
    $("key-hints").hidden = S.phase !== "ready";
    var terminal = hasBesideTerminal();
    if (S.keyHintsTerminal === terminal) return;
    S.keyHintsTerminal = terminal;
    $("key-list").replaceChildren();
    append(
      $("key-list"),
      keyHint(["/"], "search"),
      keyHint(["j", "k"], "move"),
      keyHint(["h", "l"], "switch session"),
      keyHint(["space"], "check or answer"),
      keyHint(["enter"], "open link"),
      terminal ? keyHint(["i"], "type in the terminal") : null,
    );
  }

  function revealNewCurrentTab() {
    var list = $("tabs");
    if (!list.hidden && S.listSid !== S.sid) revealCurrentTab(list);
  }

  /* Moves the list itself, never the page, and only when the selected session changed: the
     board re-renders on every refresh and must not pull a list the user is scrolling. */
  function revealCurrentTab(nav) {
    var tab = nav.querySelector('.tab[aria-current="true"]');
    if (!tab) return;
    S.listSid = S.sid;
    var list = nav.getBoundingClientRect();
    var box = tab.getBoundingClientRect();
    var bottom = list.bottom - (parseFloat(getComputedStyle(nav).scrollPaddingBottom) || 0);
    if (box.top < list.top) nav.scrollTop += box.top - list.top;
    else if (box.bottom > bottom) nav.scrollTop += box.bottom - bottom;
  }

  /* Those of the selected session. */
  function openActionsAndDecisions() {
    return NotificationRules.openActionsAndDecisions(S.items);
  }

  function needsYou(session) {
    return NotificationRules.needsYou(S.itemsBy[session.id] || []);
  }

  /* How much of `session` waits for the user, as the counts show it: the stored items of
     needsYou(), which alone are handed back and delivered, and the open mirrored items. */
  function waitingCount(session) {
    return needsYou(session).length + MirroredItems.open(session, isEnded(session)).length;
  }

  function needsYouCount() {
    return S.sessions.filter(onBoard).reduce(function (sum, s) {
      return sum + waitingCount(s);
    }, 0);
  }

  /* Title and favicon follow the needs-you count. They are written only when the count
     changes, and the icon link is replaced rather than edited because some browsers only
     notice a newly inserted one. */
  function showNeedsYouCount(count) {
    if (count === S.shownCount) return;
    S.shownCount = count;
    document.title = count > 0 ? "(" + count + ") " + PLAIN_TITLE : PLAIN_TITLE;
    var current = document.querySelector('link[rel="icon"]');
    var next = h("link", {
      rel: "icon",
      type: "image/svg+xml",
      href: count > 0 ? "favicon-badge.svg" : "favicon.svg",
    });
    current.replaceWith(next);
  }

  /* What the page shows of the state of `session`, from SessionState.shown(). Its `ending` fact
     is only what the board or a request under way says: a failure that the page alone knows of
     stands at the End session control and is forgotten with it. */
  function sessionShown(session) {
    var ended = isEnded(session);
    var ending = session.ending && session.ending.state;
    /* An end the board reports while the session is still listed as live is not over yet. */
    var underWay = endStage(session) === "ending" || (ending === "ended" && !ended);
    var deliveries = (S.itemsBy[session.id] || []).reduce(function (all, item) {
      return all.concat(
        ItemRules.answerDelivery(item, session),
        ItemRules.requestDelivery(item, session),
      );
    }, []);
    return SessionState.shown(session, {
      ended: ended,
      ending: underWay ? "ending" : ending === "failed" ? "failed" : null,
      over: !!startingOver(session.id),
      needsYou: needsYou(session).length,
      count: waitingCount(session),
      deliveries: deliveries.filter(Boolean),
      now: Date.now(),
    });
  }

  /* What the header is to show of `session`. `drawn` is all that its elements are built from, and
     so what its mark is made of; null leaves the header empty. The other values change without
     the elements being replaced. `form` is "full", "line" or "none", as PageLayout.controlParts
     gives it. A starting session has reported nothing yet, so its header is its name. */
  function headerWanted(session, switcher, form) {
    if (!session || form === "none") return { drawn: null };
    if (session.unreadable)
      return {
        drawn: {
          form: "unreadable",
          sid: session.id,
          why: session.unreadable,
          ended: isEnded(session),
        },
      };
    var title = displayedTitle(session);
    var labels = Views.labels(session, Views.registered());
    if (session.starting)
      return { drawn: { form: "name", sid: session.id, title: title, labels: labels } };
    var view = switcher ? S.view : null;
    var count = waitingCount(session);
    if (form === "line")
      return {
        drawn: { form: form, sid: session.id, title: title, labels: labels, view: view },
        count: count,
      };
    var shown = sessionShown(session);
    return {
      drawn: {
        form: form,
        sid: session.id,
        title: title,
        labels: labels,
        view: view,
        state: {
          tone: shown.tone,
          shape: shown.shape,
          label: shown.label,
          headerText: shown.headerText,
          /* Only the mark that is the count itself shows it. */
          count: shown.shape === "count" ? shown.count : null,
        },
        trouble: shown.trouble,
        since: !!ago(shown.since),
        now: shown.now,
        /* The Control view shows the message itself. */
        excerpt: S.shown.decisions ? shown.excerpt : "",
      },
      count: count,
      since: shown.since,
      updated: session.updatedAt,
      stale: shown.state === "quiet",
    };
  }

  /* Brings the header up to date. Its elements are replaced, in one step and with their values
     already written, only when something they are built from differs. */
  function updateHeader(session) {
    var head = $("session");
    var form = S.parts.header;
    var wanted = headerWanted(session, S.shown.switcher && !barStands(), form);
    var mark = wanted.drawn ? JSON.stringify(wanted.drawn) : "";
    if (mark === S.headerMark) {
      writeHeaderValues(head, wanted);
    } else {
      var content = document.createDocumentFragment();
      if (wanted.drawn) append(content, renderHead(wanted.drawn));
      writeHeaderValues(content, wanted);
      head.replaceChildren(content);
      S.headerMark = mark;
    }
    head.classList.toggle("line", form === "line");
    head.hidden = !wanted.drawn;
  }

  function writeHeaderValues(root, wanted) {
    var decisions = root.querySelector("#view-decisions");
    if (decisions) writeViewCount(decisions, wanted.count);
    var since = root.querySelector(".since");
    if (since) {
      writeTime(since, wanted.since);
      writeAttribute(since, "title", new Date(wanted.since).toLocaleString());
    }
    var updated = root.querySelector(".ago");
    if (updated) {
      updated.classList.toggle("stale", wanted.stale);
      updated.toggleAttribute("data-stale", wanted.stale);
      writeTime(updated, wanted.updated);
    }
  }

  /* `drawn` is that of headerWanted(). The count and the times are left to writeHeaderValues(). */
  function renderHead(drawn) {
    if (drawn.form === "unreadable") return renderUnreadable(drawn);
    var title = h(
      "h1",
      null,
      drawn.title,
      drawn.labels.map(function (label) {
        return [" ", h("span", { class: "chip", text: label })];
      }),
    );
    if (drawn.form === "name") return title;
    var views = drawn.view
      ? h(
          "div",
          { class: "views", role: "group", "aria-label": "View" },
          viewButton(drawn.sid, "decisions", "Decisions", drawn.view),
          viewButton(drawn.sid, "control", "Control", drawn.view),
        )
      : null;
    if (drawn.form === "line") return [title, views];
    var state = drawn.state;
    return [
      views,
      h("div", { class: "session-top" }, title, h("span", { class: "ago" })),
      h(
        "div",
        { class: "state-line" },
        state.shape === "count"
          ? tabCount(state, true)
          : state.shape
            ? stateMark(state)
            : null,
        h("span", { class: "state-label", text: state.headerText }),
        drawn.trouble ? troubleSign(drawn.trouble) : null,
        drawn.since ? h("span", { class: "since" }) : null,
      ),
      drawn.now
        ? h(
            "div",
            { class: "now-line" },
            h("span", { class: "caption", text: "Now" }),
            h("span", { class: "now", text: drawn.now }),
          )
        : null,
      drawn.excerpt ? h("p", { class: "why excerpt", text: drawn.excerpt }) : null,
    ];
  }

  function viewButton(sid, view, label, current) {
    return h(
      "button",
      {
        type: "button",
        class: "btn view",
        id: "view-" + view,
        "aria-pressed": view === current ? "true" : "false",
        onclick: function () {
          openSession(sid, view);
        },
      },
      label,
    );
  }

  /* The needs-you count on a button of the view switch; 0 shows none. */
  function writeViewCount(button, count) {
    var badge = button.querySelector(".count");
    if (!count) {
      if (badge) badge.remove();
      return;
    }
    if (!badge) {
      badge = h("span", { class: "count", title: "Needs you" });
      button.append(badge);
    }
    writeAttribute(badge, "aria-label", count + " need you");
    writeText(badge, count);
  }

  /* unlinked | ended | live */
  function controlState(session) {
    if (S.held && S.held.sid === session.id && S.terminalEnded !== session.id) return "live";
    var ending = session.ending && session.ending.state;
    if (isEnded(session) || S.terminalEnded === session.id || ending === "ended") return "ended";
    return session.controllable ? "live" : "unlinked";
  }

  function controlHint(state) {
    if (state === "unlinked")
      return "This session has not reported its terminal to the board yet, so it cannot be reached here.";
    if (state === "ended") return "This session has ended.";
    return null;
  }

  /* Side by side a Control view without a terminal keeps its bar, which says why; elsewhere the
     hint is all there is of it. */
  function showControlHint(state) {
    var text = controlHint(state);
    var bar = !!text && S.sideBySide;
    var hint = $("control-hint");
    writeText(hint, bar ? "" : text || "");
    hint.hidden = !text || bar;
    $("control-live").hidden = state !== "live" && !bar;
    if (bar) showControlState(text, CONTROL_MARKS.none);
  }

  /* The marks of what the Control bar says; `none` is for a session without a connection. */
  var CONTROL_MARKS = {
    connected: { shape: "disc", tone: "ok" },
    connecting: { shape: "dotted", tone: "idle" },
    reconnecting: { shape: "ring", tone: "warn" },
    none: { shape: "dash", tone: "idle" },
  };

  /* The mark is replaced only when it changes. */
  function showControlState(text, mark) {
    writeText($("control-state"), text);
    var box = $("control-mark");
    var name = markClass(mark);
    if (box.className === name) return;
    box.className = name;
    box.replaceChildren(icon(mark.shape));
  }

  /* What stands in the place of a closed Control view. Its mark is replaced only when it changes. */
  function renderRail(session) {
    $("terminal-rail").hidden = !session;
    if (!session) return;
    var state = sessionShown(session);
    var counted = state.shape === "count";
    var key = JSON.stringify([state.shape, state.tone, state.label, state.count]);
    if (key === S.railShown) return;
    S.railShown = key;
    var box = $("rail-state");
    box.replaceChildren();
    append(
      box,
      counted ? tabCount(state, true) : state.shape ? stateMark(state) : null,
      !counted && state.count > 0 ? tabCount(state, false) : null,
    );
  }

  /* The one place the Control view is told which session it shows and in what state. While
     both stay the same a refresh leaves what is inside untouched. */
  function showControl(session) {
    $("control").hidden = !session;
    var sid = session ? session.id : null;
    var state = session ? controlState(session) : null;
    showControlHint(state);
    if (sid === S.controlSid && state === S.controlState) return;
    showControlMenu(false);
    /* Read before the old terminal is removed, which takes the focus with it. */
    var takeOver = SessionFollow.terminalSwitch({
      state: state,
      from: S.handOver,
      shown: S.controlSid,
      focusInTerminal: $("terminal-frame").contains(document.activeElement),
    });
    S.handOver = null;
    var shownBefore = S.controlSid;
    var message = S.messageLeft;
    S.controlSid = sid;
    S.controlState = state;
    closeTerminal(takeOver.keepSize);
    /* The session menu shows this line also with no Control view. */
    if (!sid) showControlState("", CONTROL_MARKS.none);
    if (!takeOver.keepMessage) {
      S.messageLeft = sid ? null : messageLeftBehind(shownBefore);
      emptyMessageBox();
      dropPendingImages();
      /* Before the terminal opens, which takes its size from the room this leaves. */
      if (state === "live" && message && message.sid === sid) putMessageBack(message);
    }
    if (state === "live") S.terminal = openTerminal(sid);
    showTerminalKeys();
    if (S.terminal && takeOver.focus) S.terminal.term.focus();
  }

  function messageLeftBehind(sid) {
    var text = $("message-text").value;
    var images = S.pending.list();
    return text || images.length ? { sid: sid, text: text, images: images } : S.messageLeft;
  }

  function putMessageBack(message) {
    $("message-text").value = message.text;
    S.pending.putBack(message.images);
    renderPendingImages();
    var failed = S.pending.list().filter(function (entry) {
      return entry.state === "failed";
    })[0];
    if (failed) showImageStatus(failed.reason);
    growMessageBox();
  }

  /* ---------- parts around the terminal ---------- */

  /* Shows and hides what surrounds the terminal as PageLayout.controlParts says, and keeps the
     result in S.parts, by which updateHeader() draws the header. It measures nothing; what
     depends on the size of the parts is left to placeByMeasures(). Without a fine pointer the
     Control view of a live session is the compact one; a Control view holding only a hint has
     the parts of the Decisions view. */
  function applyControlParts() {
    var fine = finePointer.matches;
    var view = S.shown.control && !S.shown.decisions ? "control" : "decisions";
    if (!fine && view === "control" && !controlLive()) view = "decisions";
    var compact = !fine && view === "control";
    var session = view === "control" ? currentSession() : null;
    S.parts = PageLayout.controlParts({
      starting: !!session && session.starting === true,
      finePointer: fine,
      wide: S.arrangement === "desk",
      phone: barStands(),
      view: view,
      terminal: S.shown.control && controlLive(),
      keyboardOpen: compact && S.keyboard.open,
      low: S.low,
      squeezed: S.squeezed,
      messageFocused: S.messageFocused,
    });
    showCompact(compact);
    wrap().classList.toggle("squeezed", compact && S.squeezed);
    var parts = S.parts;
    $("phone-bar").hidden = !parts.bar;
    if (!parts.bar) showControlMenu(false);
    placeSessionsList();
    placeControlBar();
    $("start-panel").classList.toggle("over", parts.form === "over");
    var live = controlLive();
    $("terminal-frame").hidden = !parts.frame || !live;
    $("message-box").hidden = !parts.messageBox || !live;
    $("key-row").hidden = !parts.keyRow;
  }

  /* Held rather than looked up by its id: it moves between the sessions page and its own bar. */
  var startButton = $("start-open");

  /* Under the bar the list of sessions is a page of its own, shown while it is open, with the
     start button at its end; at the side it is always there, with the button at its head. The
     one button moves, so its listener and its state go with it. */
  function placeSessionsList() {
    var paged = barStands();
    if (!paged) S.pageOpen = false;
    var list = $("tabs");
    list.hidden = paged ? !S.pageOpen : !tabsWanted();
    var home = paged ? list : $("start-bar");
    if (home.lastElementChild !== startButton) home.append(startButton);
    startButton.hidden = S.phase !== "ready";
    $("start-bar").hidden = paged || S.phase !== "ready";
    wrap().toggleAttribute("data-sessions-open", S.pageOpen);
    $("sessions-switch").setAttribute("aria-expanded", S.pageOpen ? "true" : "false");
    /* Nothing behind the sessions page takes the focus. */
    [".workspace", ".sessions-foot"].forEach(function (part) {
      document.querySelector(part).inert = S.pageOpen;
    });
  }

  /* The Control bar heads the Control view; under the bar it is the session menu, in either view. */
  function placeControlBar() {
    var controls = $("control-bar");
    var bar = $("phone-bar");
    if (barStands()) {
      if (controls.parentNode !== bar) bar.append(controls);
    } else if (controls.parentNode === bar) {
      $("control-live").insertBefore(controls, $("terminal-frame"));
    }
  }

  function openSessionsPage() {
    showControlMenu(false);
    S.pageOpen = true;
    render();
    var list = $("tab-list");
    (
      list.querySelector('.tab[aria-current="true"]') ||
      list.querySelector(".tab") ||
      startButton
    ).focus();
  }

  function closeSessionsPage() {
    if (!S.pageOpen) return;
    S.pageOpen = false;
    render();
    $("sessions-switch").focus({ preventScroll: true });
  }

  /* Measures the page as it now is, and places by it what depends on the size of other parts. */
  function placeByMeasures() {
    measureBar();
    placeStartForm();
  }

  /* The compact view begins below the bar, whose height is 0 while it is hidden. */
  function measureBar() {
    writeProperty(wrap(), "--bar-height", $("phone-bar").offsetHeight + "px");
  }

  function controlLive() {
    var session = S.phase === "ready" ? currentSession() : null;
    return !!session && !session.unreadable && controlState(session) === "live";
  }

  function showCompact(on) {
    if (on === S.compact) return;
    S.compact = on;
    wrap().classList.toggle("compact", on);
    document.documentElement.classList.toggle("compact", on);
    rescaleTerminalSoon();
  }

  /* The bar's view switch is rebuilt only when what it shows changes, so a refresh never replaces
     a button under a finger. */
  function renderBar(session) {
    var switcher = barStands() && S.shown.switcher;
    var count = switcher ? waitingCount(session) : 0;
    var key = switcher ? JSON.stringify([session.id, S.view, count]) : "";
    if (key !== S.barViewsShown) {
      S.barViewsShown = key;
      var views = $("bar-views");
      views.replaceChildren();
      if (switcher) {
        var decisions = viewButton(session.id, "decisions", "Decisions", S.view);
        writeViewCount(decisions, count);
        views.append(decisions, viewButton(session.id, "control", "Control", S.view));
      }
    }
    /* The menu of a session that is not live holds nothing. */
    $("control-menu").disabled = !controlLive();
    showBarTitle();
  }

  /* What the open Control view's terminal says while it is not connected, in its short form
     where it has one; "" otherwise. */
  function terminalNote(session) {
    if (!S.terminal || S.shown.decisions || S.controlSid !== session.id) return "";
    var state = $("control-state").textContent;
    return state === "Connected" ? "" : S.stateBrief || state;
  }

  function otherSessionsWaiting() {
    return tabbedSessions().filter(function (s) {
      return s.id !== S.sid && sessionShown(s).state === "waiting";
    }).length;
  }

  /* The count of what waits, the session's title over its state, and how many other sessions
     wait. Elements are replaced only when what they show changes. */
  function showBarTitle() {
    if (!barStands()) return;
    var session = S.phase === "ready" ? currentSession() : null;
    var shown = session && !session.unreadable ? sessionShown(session) : null;
    var note = session ? terminalNote(session) : "";
    writeText($("bar-name"), session ? displayedTitle(session) : "Sessions");

    var label = note || (shown ? shown.label : "");
    $("bar-state").hidden = !label;
    writeText($("bar-label"), label);

    /* A mark that is the count itself stands in the lead, with the count. */
    var marked = !note && !!shown && !!shown.shape && shown.shape !== "count";
    var count = shown ? shown.count : 0;
    var others = otherSessionsWaiting();
    var key = JSON.stringify([
      marked ? markClass(shown) : "",
      count,
      count ? [shown.shape === "count", shown.label] : null,
      others,
    ]);
    if (key === S.barShown) return;
    S.barShown = key;

    var mark = $("bar-mark");
    mark.className = marked ? markClass(shown) : "";
    mark.replaceChildren();
    if (marked) mark.append(icon(shown.shape));
    $("bar-lead").replaceChildren();
    if (count) $("bar-lead").append(tabCount(shown, shown.shape === "count"));
    $("bar-others").replaceChildren();
    if (others) {
      var said = others + (others === 1 ? " other session" : " other sessions") + " waiting for you";
      $("bar-others").append(
        h("span", {
          class: "count count-mark",
          role: "img",
          title: said,
          "aria-label": said,
          text: "+" + others,
        }),
      );
    }
  }

  /* The session menu holds the Control bar: the terminal's state and the End session control. */
  function showControlMenu(open) {
    S.menuOpen = open;
    $("control-bar").classList.toggle("open", open);
    $("control-menu").setAttribute("aria-expanded", open ? "true" : "false");
  }

  /* ---------- arrangement and widths ---------- */

  var finePointer = matchMedia("(pointer: fine)");

  function wrap() {
    return document.querySelector(".wrap");
  }

  /* Works out from the page's own measures how the window is arranged, and renders the page again
     when that changes. */
  function updateLayout() {
    var frame = getComputedStyle($("terminal-frame"));
    /* What the columns take of the window on a wide desk, where the document does not scroll. */
    var desk = {
      padLeft: 0,
      padRight: 0,
      scrollbar: 0,
      handle: parseFloat(cssValue("--handle")),
      gap: parseFloat(cssValue("--handle")),
      column: parseFloat(cssValue("--main-width")),
      frameSides:
        parseFloat(frame.borderLeftWidth) +
        parseFloat(frame.borderRightWidth) +
        2 * parseFloat(cssValue("--term-inset")),
      cellWidth: cellWidth(terminalFontSize(), cssValue("--terminal-font")),
    };
    /* The size differs between the window sizes, and the line height follows the zoom. */
    if (S.terminal) sizeTerminalFont(S.terminal.term);
    S.needed = PageLayout.sideBySideWidth(desk);
    var arrangement = PageLayout.arrangement({
      windowWidth: window.innerWidth,
      needed: S.needed,
      finePointer: finePointer.matches,
    });
    S.measures =
      arrangement === "desk" ? desk : Object.assign({}, desk, { scrollbar: scrollbarWidth() });
    if (arrangement !== S.arrangement || finePointer.matches !== S.fine) {
      if ((S.sideBySide || S.shown.rail) && arrangement !== "desk") goOnInFocusedView();
      S.arrangement = arrangement;
      S.fine = finePointer.matches;
      S.listSid = null;
      render();
    } else {
      if (sizeColumns()) rescaleTerminalSoon();
      placeStartForm();
    }
  }

  /* Where only one of the two views stays on screen, it is the one that has the focus, or the only
     one that was open. */
  function goOnInFocusedView() {
    var focused = document.activeElement;
    var view = $("control").contains(focused)
      ? "control"
      : S.shown.rail || $("app").contains(focused)
        ? "decisions"
        : S.view;
    if (!S.sid || view === S.view) return;
    rememberView(S.sid, view);
    showFragment(S.sid, view);
    S.view = view;
  }

  /* The width of a classic scrollbar, 0 where scrollbars overlay the page. */
  function scrollbarWidth() {
    var probe = h("div", {
      style: "position: absolute; top: -100px; width: 100px; height: 50px; overflow: scroll",
    });
    document.body.append(probe);
    var width = probe.offsetWidth - probe.clientWidth;
    probe.remove();
    return width;
  }

  /* Says whether the layout or the widths of the columns changed. */
  function showSideBySide(on) {
    var changed = on !== S.sideBySide;
    S.sideBySide = on;
    if (S.adjustment && !S.adjustment.handle.stands()) endAdjustment(true);
    $("terminal-close").hidden = !on;
    if (changed) showTerminalKeys();
    var resized = sizeColumns();
    return changed || resized;
  }

  /* Side by side, the keyboard goes to the terminal only after the `i` key or a click, and the
     terminal is not a stop of Tab; the hint in the Control bar says which way the focus goes
     next. */
  function showTerminalKeys() {
    var input = S.terminal && S.terminal.term.textarea;
    if (input) {
      if (S.sideBySide) input.tabIndex = -1;
      else input.removeAttribute("tabindex");
    }
    var keys = $("control-keys");
    var named = S.sideBySide && !!S.terminal;
    keys.hidden = !named;
    keys.replaceChildren();
    if (named)
      keys.append(
        S.terminalFocused
          ? keyHint(["Alt", "`"], "back to Decisions")
          : keyHint(["i"], "or click to type here"),
      );
  }

  /* The chord that leaves the terminal puts the focus on the Decisions half. */
  function leaveTerminal(t) {
    if (rows().length) focusCursor();
    else t.term.blur();
  }

  /* Gives the sessions list and the Decisions half their widths. The list comes first: the halves
     share what it leaves. Beside the rail the first column of the Decisions view keeps the width it
     has beside the terminal, so closing and opening wraps none of its lines anew. Says whether a
     width changed. */
  function sizeColumns() {
    if (!S.measures) return false;
    S.measures.sessions = handleWidth(SESSIONS_HANDLE);
    var sessions = SESSIONS_HANDLE.stands() ? S.measures.sessions : null;
    var decisions = DIVIDER.stands() || S.shown.rail ? handleWidth(DIVIDER) : null;
    if (sessions === S.sessionsWidth && decisions === S.decisionsWidth) return false;
    S.sessionsWidth = sessions;
    S.decisionsWidth = decisions;
    /* The lines in the lists wrap differently at another width. */
    keepPlace(function () {
      writeWidth("--sessions-width", sessions);
      writeWidth("--main-width", decisions);
    });
    return true;
  }

  /* The two handles between the columns, each with the width of the part before it: what it is
     stored as, its limits, and what the handle's keys do and its values are. */
  var SESSIONS_HANDLE = {
    id: "sessions-handle",
    key: "agent-board.sessions",
    stored: null, // the sessions list's width, or null for its default
    stands: function () {
      return S.arrangement !== "phone";
    },
    shownWidth: function () {
      return S.sessionsWidth;
    },
    limits: function () {
      return PageLayout.sessionsRoom(S.measures, window.innerWidth);
    },
    read: PageLayout.readSessionsWidth,
    text: PageLayout.sessionsText,
    clamp: PageLayout.sessionsWidth,
    storedWidth: PageLayout.sessionsWidth,
    keyAction: PageLayout.sessionsKey,
    values: PageLayout.sessionsValues,
  };
  var DIVIDER = {
    id: "divider",
    key: "agent-board.split",
    stored: null, // the Decisions half's share of the two halves' width, or null for its default
    stands: function () {
      return S.sideBySide;
    },
    shownWidth: function () {
      return S.decisionsWidth;
    },
    limits: function () {
      return PageLayout.halves(S.measures, window.innerWidth);
    },
    read: PageLayout.readSplit,
    text: PageLayout.splitText,
    clamp: PageLayout.clampDecisions,
    storedWidth: PageLayout.decisionsWidth,
    keyAction: PageLayout.dividerKey,
    values: function (width, halves) {
      var size = S.terminal ? fittingSize(S.terminal) : null;
      return PageLayout.separatorValues(width, halves, size ? size.cols : null);
    },
  };
  var HANDLES = [SESSIONS_HANDLE, DIVIDER];

  /* The width that the adjustment going on gives the part before `handle`, or else the stored one. */
  function handleWidth(handle) {
    return adjusting(handle)
      ? handle.clamp(S.adjustment.width, handle.limits())
      : handle.storedWidth(handle.stored, handle.limits());
  }

  function adjusting(handle) {
    return !!S.adjustment && S.adjustment.handle === handle;
  }

  /* The style sheet's own width holds while `width` is that or null. */
  function writeWidth(name, width) {
    if (width === null || width === parseFloat(cssValue(name))) wrap().style.removeProperty(name);
    else writeProperty(wrap(), name, width + "px");
  }

  function readStoredWidth(handle) {
    handle.stored = handle.read(storedValue(handle.key));
  }

  /* An adjustment is one change of a handle's width by the user, from its first step to its end.
     The width is stored and the session resized only at the end. */
  function startAdjustment(handle) {
    endAdjustment();
    var width = handle.shownWidth();
    S.adjustment = {
      handle: handle,
      from: width,
      width: width, // what the user's last step asked for
      text: null, // that width as it is stored, worked out in the window it was chosen in
      reset: false, // the last step went back to nothing stored
      storedMeanwhile: false, // another page stored a width
      counted: false, // a step has counted as using the page
      drag: null, // the pointer that moves the handle: its id, and where and how wide it began
      keysDown: [], // the codes of the handle's keys that are held, without a drag
      endTimer: 0, // ends the adjustment made with keys, once none has been held for a while
    };
    if (S.terminal) S.terminal.size.adjustmentStarted();
  }

  /* A step of an adjustment, unlike the press that starts a drag, is a use of the page. Only the
     first one counts: a later one would undo a loss of the focus in the middle of the adjustment.
     The adjustment has started by then, so the size asked for by this use waits for its end. */
  function countAsUse() {
    if (S.adjustment.counted) return;
    S.adjustment.counted = true;
    if (S.terminal) S.terminal.size.used();
  }

  function adjustWidth(width) {
    countAsUse();
    var handle = S.adjustment.handle;
    var limits = handle.limits();
    S.adjustment.width = handle.clamp(width, limits);
    S.adjustment.text = handle.text(S.adjustment.width, limits);
    S.adjustment.reset = false;
    if (sizeColumns()) rescaleTerminalSoon();
  }

  function resetWidth() {
    countAsUse();
    var handle = S.adjustment.handle;
    S.adjustment.width = handle.storedWidth(null, handle.limits());
    S.adjustment.text = null;
    S.adjustment.reset = true;
    if (sizeColumns()) rescaleTerminalSoon();
  }

  /* `cut` when the adjustment ends because the handle or the terminal goes. */
  function endAdjustment(cut) {
    var ended = S.adjustment;
    if (!ended) return;
    S.adjustment = null;
    clearTimeout(ended.endTimer);
    if (ended.drag) releaseHandle(ended.handle, ended.drag.pointer);
    var widthChanged = ended.width !== ended.from;
    if (widthChanged || ended.reset) {
      ended.handle.stored = ended.handle.read(ended.text);
      storeValue(ended.handle.key, ended.text);
    } else if (ended.storedMeanwhile) {
      readStoredWidth(ended.handle);
    }
    if (sizeColumns()) rescaleTerminalSoon();
    if (!S.terminal) return;
    if (cut) S.terminal.size.adjustmentCut();
    else S.terminal.size.adjustmentEnded(widthChanged);
  }

  function startHandleDrag(handle, e) {
    if (!e.isPrimary || e.button !== 0) return;
    startAdjustment(handle);
    S.adjustment.drag = {
      pointer: e.pointerId,
      startX: e.clientX,
      lastX: e.clientX,
      startWidth: S.adjustment.width,
    };
    $(handle.id).setPointerCapture(e.pointerId);
    $(handle.id).classList.add("dragging");
    wrap().classList.add("dragging-handle");
  }

  function handleDrag(handle, e) {
    var drag = adjusting(handle) && S.adjustment.drag;
    return drag && drag.pointer === e.pointerId ? drag : null;
  }

  function moveHandle(handle, e) {
    var drag = handleDrag(handle, e);
    if (!drag || e.clientX === drag.lastX) return;
    drag.lastX = e.clientX;
    adjustWidth(drag.startWidth + e.clientX - drag.startX);
  }

  function endHandleDrag(handle, e) {
    if (handleDrag(handle, e)) endAdjustment();
  }

  function releaseHandle(handle, pointer) {
    var el = $(handle.id);
    el.classList.remove("dragging");
    wrap().classList.remove("dragging-handle");
    if (el.hasPointerCapture(pointer)) el.releasePointerCapture(pointer);
  }

  function resetHandle(handle) {
    startAdjustment(handle);
    resetWidth();
    endAdjustment();
  }

  /* A run of key presses on a handle, held keys included, is one adjustment. A key of the handle
     is stopped, so that the arrows do not also step between sessions. */
  function pressHandleKey(handle, e) {
    var action = handle.keyAction(e, handle.shownWidth(), handle.limits());
    if (!action) return;
    e.preventDefault();
    e.stopPropagation();
    if (S.adjustment && S.adjustment.drag) return;
    if (!adjusting(handle)) startAdjustment(handle);
    clearTimeout(S.adjustment.endTimer);
    if (S.adjustment.keysDown.indexOf(e.code) < 0) S.adjustment.keysDown.push(e.code);
    if (action.reset) resetWidth();
    else adjustWidth(action.width);
  }

  /* The key is known by its code: a modifier pressed meanwhile does not keep it held. */
  function releaseHandleKey(handle, e) {
    if (!adjusting(handle)) return;
    var adjustment = S.adjustment;
    var held = adjustment.keysDown.indexOf(e.code);
    if (held < 0) return;
    adjustment.keysDown.splice(held, 1);
    if (!adjustment.keysDown.length) {
      adjustment.endTimer = setTimeout(endAdjustment, HANDLE_KEYS_END_MS);
    }
  }

  /* A drag does not depend on the focus. */
  function endHandleKeys(handle) {
    if (adjusting(handle) && !S.adjustment.drag) endAdjustment();
  }

  function listenToHandle(handle) {
    var el = $(handle.id);
    function listen(type, act) {
      el.addEventListener(type, function (e) {
        act(handle, e);
      });
    }
    listen("pointerdown", startHandleDrag);
    listen("pointermove", moveHandle);
    ["pointerup", "pointercancel", "lostpointercapture"].forEach(function (type) {
      listen(type, endHandleDrag);
    });
    listen("dblclick", resetHandle);
    listen("keydown", pressHandleKey);
    listen("keyup", releaseHandleKey);
    listen("blur", endHandleKeys);
    /* Keeps the focus where it is and selects no text. Cancelling pointerdown would not do: the
       browser would then send no mousedown at all. */
    el.addEventListener("mousedown", function (e) {
      e.preventDefault();
    });
  }

  /* Tells assistive technology the values and limits of the handles on screen. */
  function describeHandles() {
    HANDLES.forEach(function (handle) {
      var width = handle.shownWidth();
      if (width === null) return;
      var values = handle.values(width, handle.limits());
      Object.keys(values).forEach(function (name) {
        writeAttribute($(handle.id), "aria-value" + name, String(values[name]));
      });
    });
  }

  /* Holds the start form that is open over the page below the bar. Beside a list at the side it
     starts at the window's top. */
  function placeStartForm() {
    if (!barStands()) wrap().style.removeProperty("--form-top");
    if (!barStands() || S.start.form !== "shown" || S.parts.form !== "over") return;
    var top = $("phone-bar").getBoundingClientRect().bottom;
    writeProperty(wrap(), "--form-top", top + "px");
  }

  /* ---------- End session control ---------- */

  /* idle | confirming | ending, as far as the page and the board's `ending` say */
  function endStage(session) {
    var ending = session.ending && session.ending.state;
    if (S.endRequests[session.id] || ending === "ending") return "ending";
    return S.endConfirm === session.id ? "confirming" : "idle";
  }

  function endReason(session) {
    if (S.endError && S.endError.sid === session.id) return S.endError.reason;
    var ending = session.ending;
    return ending && ending.state === "failed"
      ? "Could not end this session: " + str(ending.reason)
      : "";
  }

  function controlSession() {
    return S.controlSid ? sessionOf(S.controlSid) : null;
  }

  /* The session whose End session control the page offers: under the bar the one on screen,
     whose menu is there in either view; otherwise that of the Control view. */
  function endControlSession() {
    if (!barStands()) return controlSession();
    return controlLive() ? currentSession() : null;
  }

  /* The confirmation falls back by itself, so a tap meant for another moment cannot end a
     session. */
  function confirmEnd(sid) {
    clearTimeout(S.endConfirmTimer);
    S.endConfirm = sid;
    if (!sid) return;
    S.endConfirmTimer = setTimeout(function () {
      if (S.endConfirm !== sid) return;
      S.endConfirm = null;
      renderEndControl(endControlSession());
    }, END_CONFIRM_MS);
  }

  function endSession(sid) {
    var starting = startingName(sid) !== null;
    var accepted = false;
    confirmEnd(null);
    S.endError = null;
    S.endRequests[sid] = {};
    renderEndControl(endControlSession());
    requestRender();
    sendForReply(sessionPath(sid) + "/ending", {})
      .then(
        function (reply) {
          accepted = reply.ok;
          var error = str(reply.body && reply.body.error);
          var refused = reply.status === 409 ? error : "";
          var ended = refused === "this session has ended";
          var uncontrollable = refused === "this session is not controllable";
          /* No longer a starting session: the refreshed board shows what became of it. */
          var gone = starting && reply.status === 404;
          if (ended) S.terminalEnded = sid;
          else if (!reply.ok && !uncontrollable && !gone)
            S.endError = {
              sid: sid,
              reason: "Could not end this session: " + (error || "HTTP " + reply.status),
            };
          /* A refresh that fails is for the poll to report. */
          return refresh().catch(function () {});
        },
        function () {
          S.endError = { sid: sid, reason: "Could not reach the board. Try again." };
        },
      )
      .then(function () {
        if (starting && accepted) awaitStartingEnd(sid);
        else delete S.endRequests[sid];
        requestRender();
      });
  }

  /* The board says nothing about the ending of a starting session: the session leaves the board
     once it has ended, and stays listed when the ending failed. */
  function awaitStartingEnd(sid) {
    var request = S.endRequests[sid];
    if (!request) return;
    setTimeout(function () {
      if (S.endRequests[sid] !== request) return;
      delete S.endRequests[sid];
      if (S.controlSid === sid)
        S.endError = { sid: sid, reason: "Could not end this session: it is still running" };
      requestRender();
    }, STARTING_END_MS);
  }

  function forgetStartingEnds() {
    Object.keys(S.endRequests).forEach(function (sid) {
      if (startingName(sid) !== null && !startingListed(sid)) delete S.endRequests[sid];
    });
  }

  function forgetStartsMade() {
    Object.keys(S.startsMade).forEach(function (id) {
      if (!sessionOf(id)) delete S.startsMade[id];
    });
  }

  function endControlParts(session, stage, reason) {
    var sid = session.id;
    if (stage === "ending")
      return h("span", { class: "end-status", role: "status", text: "Ending…" });
    var reasonLine = reason
      ? h("span", { class: "end-reason", role: "status", text: reason })
      : null;
    if (stage === "confirming")
      return [
        reasonLine,
        h("button", {
          type: "button",
          class: "btn quiet danger",
          id: "end-confirm",
          text: "End " + displayedTitle(session) + "?",
          onclick: function () {
            endSession(sid);
          },
        }),
        h("button", {
          type: "button",
          class: "btn quiet",
          id: "end-cancel",
          text: "Cancel",
          onclick: function () {
            confirmEnd(null);
            renderEndControl(endControlSession());
          },
        }),
      ];
    return [
      reasonLine,
      h("button", {
        type: "button",
        class: "btn",
        id: "end-session",
        text: "End session",
        onclick: function () {
          confirmEnd(sid);
          renderEndControl(endControlSession());
        },
      }),
    ];
  }

  /* Rebuilds the control only when what it shows changes, so the poll never replaces a
     button under a finger. It belongs to a live session. */
  function renderEndControl(session) {
    var live = session && controlState(session) === "live" && !startingOver(session.id);
    var shown = live ? session : null;
    var sid = shown ? shown.id : null;
    if (S.endConfirm !== sid) confirmEnd(null);
    if (S.endError && S.endError.sid !== sid) S.endError = null;
    var stage = shown ? endStage(shown) : "idle";
    if (stage === "ending") S.endError = null;
    var reason = shown && stage !== "ending" ? endReason(shown) : "";
    var title = shown ? displayedTitle(shown) : "";
    var key = JSON.stringify([sid, stage, title, reason]);
    if (key === S.endShown) return;
    S.endShown = key;
    var actions = $("control-actions");
    var focused = actions.contains(document.activeElement);
    actions.replaceChildren();
    if (shown) append(actions, endControlParts(shown, stage, reason));
    S.endingShown = stage === "ending";
    enableControlInputs(!!S.terminal && S.terminal.connected);
    var first = actions.querySelector("button");
    if (focused && first) first.focus({ preventScroll: true });
    rescaleTerminalSoon();
  }

  /* ---------- terminal ---------- */

  /* The terminal of the open Control view, with its WebSocket to the session's terminal. It
     reconnects until the view closes or the session ends. */
  function openTerminal(sid) {
    var scaled = h("div", { class: "terminal-scaled" });
    $("terminal-frame").replaceChildren(scaled);
    var t = {
      sid: sid,
      term: new Terminal({
        vtExtensions: { kittyKeyboard: true },
        scrollback: 5000,
        fontFamily: cssValue("--terminal-font"),
        theme: terminalTheme(),
        cursorBlink: false,
      }),
      scaled: scaled,
      scale: 1,
      frameRoom: Infinity, // the height the frame must not exceed
      cut: false, // whether the frame is lower than the terminal
      socket: null,
      connected: false,
      responder: false,
      retries: 0,
      retryTimer: 0,
      silenceTimer: 0,
      queue: null,
      size: null,
      line: null, // the ImageAttach.ImageLine of a session that takes images
      pasteKey: null, // the ImageAttach.PasteKey of such a session
      pastingPath: false, // the line's own paste is on its way through the emulator
    };
    sizeTerminalFont(t.term);
    t.term.open(scaled);
    /* The chord that leaves the terminal reaches xterm.js for every event type of the key; none of
       them may send anything to the program. */
    t.term.attachCustomKeyEventHandler(function (e) {
      if (S.sideBySide && PageLayout.leavesTerminal(e)) {
        if (e.type === "keydown") {
          e.preventDefault();
          leaveTerminal(t);
        }
        return false;
      }
      /* The browser pastes on a Ctrl+V that xterm.js does not see. */
      return !t.pasteKey || !t.pasteKey.withholds(e);
    });
    t.size = new TerminalSize.Follower(
      {
        measure: function () {
          return fittingSize(t);
        },
        current: function () {
          return { cols: t.term.cols, rows: t.term.rows };
        },
        send: function (frame) {
          if (!t.connected) return false;
          sendTerminal(t, JSON.stringify(frame));
          return true;
        },
        mayHaveSettled: function () {
          if (t.line) t.line.changed();
        },
      },
      { visible: !document.hidden, focused: document.hasFocus() },
    );
    /* A size change made by someone else only rescales the terminal: it is not the page's own
       room changing, so it never reaches the follower. */
    t.queue = new TerminalQueue(t.term, {
      output: function () {
        if (t.line) t.line.changed();
      },
      size: function () {
        t.size.sizeApplied();
        rescaleTerminal(t);
        if (t.line) t.line.changed();
      },
      reset: function () {
        t.size.resetApplied();
        if (t.line) t.line.interrupted();
      },
      responder: function (isResponder) {
        t.responder = isResponder;
        t.size.responderApplied(isResponder);
        if (t.line) t.line.changed();
      },
    });
    var session = sessionOf(sid);
    if (S.images && session && session.images === true) {
      t.line = openImageLine(t);
      t.pasteKey = new ImageAttach.PasteKey(function () {
        pressKey(t, CTRL_V);
      });
    }
    answerQueriesOnlyAsResponder(t);
    t.term.onRender(function () {
      if (t.cut) placeTerminal(t);
    });
    t.term.onResize(function () {
      if (t.line) t.line.interrupted();
    });
    t.term.onData(function (text) {
      var data = new TextEncoder().encode(text);
      if (t.pastingPath || ImageAttach.isReport(text)) sendTerminal(t, data);
      else sendInput(t, data);
    });
    t.term.onBinary(function (text) {
      sendInput(
        t,
        Uint8Array.from(text, function (c) {
          return c.charCodeAt(0) & 0xff;
        }),
      );
    });
    rescaleTerminal(t);
    connectTerminal(t);
    return t;
  }

  function closeTerminal(keepSize) {
    endAdjustment(true);
    var t = S.terminal;
    if (!t) return;
    S.terminal = null;
    if (t.pasteKey) t.pasteKey.cancel();
    closeImageLine(t);
    /* The same session host is behind the new sid, and its new connection takes the size within
       the host's wait for a new owner: dropped first, the socket gives nothing back. */
    if (keepSize) dropTerminalSocket(t);
    /* While the socket is still open, so the session size goes back before the connection closes. */
    t.size.close();
    t.queue.close();
    clearTimeout(t.retryTimer);
    if (!keepSize) dropTerminalSocket(t);
    t.term.dispose();
    S.terminalFocused = false;
    $("terminal-frame").replaceChildren();
    $("terminal-frame").style.height = "";
    enableControlInputs(false);
  }

  var characters = document.createElement("canvas").getContext("2d");

  /* The unrounded width of one terminal cell. xterm.js sizes its cells from this measurement, so
     the width of a character does not depend on how many columns the terminal has, as
     screen.offsetWidth / cols does after rounding. */
  function cellWidth(fontSize, fontFamily) {
    characters.font = fontSize + "px " + fontFamily;
    return characters.measureText("W").width;
  }

  function cssValue(name) {
    return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  }

  function terminalFontSize() {
    return parseFloat(cssValue("--term-size"));
  }

  /* xterm.js takes the line height as a multiple of the font's height, which it rounds up to
     whole device pixels, and rounds the product down to them. */
  function terminalLineHeight(fontSize, fontFamily) {
    characters.font = fontSize + "px " + fontFamily;
    var metrics = characters.measureText("W");
    var font = Math.ceil(
      (metrics.fontBoundingBoxAscent + metrics.fontBoundingBoxDescent) * devicePixelRatio,
    );
    var line = Math.round(parseFloat(cssValue("--term-leading")) * devicePixelRatio);
    /* The half pixel keeps the rounding down from losing a whole one; 1 is the least allowed. */
    return font ? Math.max(1, (line + 0.5) / font) : 1;
  }

  function sizeTerminalFont(term) {
    var size = terminalFontSize();
    term.options.fontSize = size;
    term.options.lineHeight = terminalLineHeight(size, term.options.fontFamily);
  }

  function terminalTheme() {
    var theme = {
      background: cssValue("--term-bg"),
      foreground: cssValue("--term-fg"),
      cursor: cssValue("--term-fg"),
      cursorAccent: cssValue("--term-bg"),
      selectionBackground: cssValue("--term-selection"),
    };
    TERMINAL_COLOURS.forEach(function (name) {
      var token = name.replace(/[A-Z]/, function (letter) {
        return "-" + letter.toLowerCase();
      });
      theme[name] = cssValue("--term-" + token);
    });
    return theme;
  }

  function paintTerminal() {
    if (S.terminal) S.terminal.term.options.theme = terminalTheme();
  }

  function connectTerminal(t) {
    clearTimeout(t.retryTimer);
    t.retryTimer = 0;
    var session = sessionOf(t.sid);
    if (!session || controlState(session) !== "live") {
      render();
      return;
    }
    if (session.starting && (startingOver(t.sid) || !startingListed(t.sid))) {
      showTerminalState(t, terminalState(t));
      return;
    }
    var socket = new WebSocket(terminalUrl(t.sid));
    socket.binaryType = "arraybuffer";
    t.socket = socket;
    showTerminalState(t, terminalState(t));
    socket.onopen = function () {
      t.retries = 0;
      t.connected = true;
      t.size.connected();
      showTerminalState(t, terminalState(t));
      watchTerminalSilence(t);
    };
    socket.onmessage = function (e) {
      watchTerminalSilence(t);
      if (typeof e.data === "string") terminalMessage(t, e.data);
      else t.queue.output(new Uint8Array(e.data));
    };
    socket.onclose = function () {
      retryTerminal(t);
    };
  }

  /* What is said of the terminal: `line` in the Control bar, and `brief`, where there is one, in
     its place in the bar above the page. */
  function terminalState(t) {
    var over = startingOver(t.sid);
    if (over) return over;
    if (t.connected) return connectedState(t.sid);
    return { line: t.retries ? "Reconnecting… (attempt " + t.retries + ")" : "Connecting…" };
  }

  /* The terminal connection of the starting session `id`, as SessionStarting.decide takes it. The
     page opens none while the board does not list the session, so one that is neither open nor
     about to be opened is lost. */
  function startingConnection(id) {
    var t = S.terminal;
    if (!t || t.sid !== id) return "lost";
    if (t.connected) return "open";
    return t.retries < 2 && (t.socket || t.retryTimer) ? "connecting" : "lost";
  }

  /* Connects the terminal again once the board lists its starting session again. */
  function resumeStartingTerminal(id) {
    var t = S.terminal;
    if (t && t.sid === id && !t.socket && !t.retryTimer && startingListed(id)) connectTerminal(t);
  }

  function connectedState(sid) {
    var name = startingName(sid);
    return name === null
      ? { line: "Connected" }
      : {
          line: name + " has not registered yet; if it asks something, answer it here",
          brief: "not registered yet; answer it here",
        };
  }

  function dropTerminalSocket(t) {
    clearTimeout(t.silenceTimer);
    var socket = t.socket;
    t.socket = null;
    t.connected = false;
    t.responder = false;
    t.size.disconnected();
    t.queue.drop();
    if (t.line) t.line.interrupted();
    if (!socket) return;
    socket.onopen = socket.onmessage = socket.onclose = null;
    socket.close();
  }

  function retryTerminal(t) {
    dropTerminalSocket(t);
    t.retries++;
    showTerminalState(t, terminalState(t));
    if (startingOver(t.sid)) return;
    var delay = TERMINAL_RETRY_S[Math.min(t.retries, TERMINAL_RETRY_S.length) - 1];
    t.retryTimer = setTimeout(function () {
      connectTerminal(t);
    }, delay * 1000);
  }

  /* Without a frame for this long, not even the server's regular "alive", the connection is
     taken for dead. */
  function watchTerminalSilence(t) {
    clearTimeout(t.silenceTimer);
    t.silenceTimer = setTimeout(function () {
      retryTerminal(t);
    }, TERMINAL_SILENT_MS);
  }

  /* Coming back to the page or to the network retries at once rather than after the delay. */
  function wakeTerminal() {
    var t = S.terminal;
    if (t && !t.socket && !document.hidden) connectTerminal(t);
  }

  function controlMark(t) {
    if (t.connected) return CONTROL_MARKS.connected;
    if (S.terminalEnded === t.sid || startingOver(t.sid)) return CONTROL_MARKS.none;
    return t.retries ? CONTROL_MARKS.reconnecting : CONTROL_MARKS.connecting;
  }

  function showTerminalState(t, state) {
    showControlState(state.line, controlMark(t));
    S.stateBrief = state.brief || null;
    showBarTitle();
    enableControlInputs(t.connected);
  }

  /* The message box keeps its text while not connected; only what sends is disabled. */
  function enableControlInputs(connected) {
    var sends = connected && !S.endingShown;
    $("message-text").disabled = S.endingShown;
    $("message-text").readOnly = S.sending;
    $("message-send").disabled = !sends || S.sending || S.intake.isBusy();
    $("key-row").querySelectorAll("button").forEach(function (button) {
      button.disabled = !sends;
    });
    $("image-add").disabled = !sends || S.sending;
    $("pending-images").querySelectorAll("button").forEach(function (button) {
      button.disabled = S.sending;
    });
  }

  /* ---------- message box and key row ---------- */

  /* One line, unless S.parts lets it grow: while it has the focus or holds text, or with the
     focus only. In the compact view it grows only as far as the terminal keeps its fewest rows.
     While images go into the prompt it keeps its height, as the row of pending images does, unless
     the viewport changes: a changed room resizes the session, which ends the wait for a label. */
  function sizeMessageBox() {
    if (S.pendingHeld && placedInThisViewport()) {
      placePendingImages();
      return;
    }
    var field = $("message-text");
    var shown = field.style.height;
    /* One line, which is where the row of pending images is placed from. */
    field.style.height = "";
    var placement = pendingPlacement();
    /* As it was on screen: showPendingRow() may measure the page before it changes anything. */
    field.style.height = shown;
    showPendingRow(placement, fitMessageText);
  }

  function fitMessageText() {
    var field = $("message-text");
    var grows = S.parts.messageGrows;
    var focused = document.activeElement === field;
    field.style.height = "";
    if (focused || (grows === "focus-or-text" && field.value !== "")) {
      field.style.height = "auto";
      var borders = field.offsetHeight - field.clientHeight;
      var wanted = field.scrollHeight + borders;
      field.style.height = (S.compact ? compactMessageHeight(wanted) : wanted) + "px";
      if (S.compact && focused) revealCaret(field);
    }
  }

  /* A browser scrolls a field to its caret at a key typed, but not when the field gets lower or
     narrower. A copy holding the text as far as the end of the caret's word ends with the caret's
     line. */
  function revealCaret(field) {
    if (field.scrollHeight <= field.clientHeight) return;
    var caret = field.selectionEnd;
    var copy = h("textarea", { class: "field", rows: "1", "aria-hidden": "true" });
    Object.assign(copy.style, {
      position: "absolute",
      visibility: "hidden",
      overflow: "hidden",
      width: field.clientWidth + 2 * field.clientLeft + "px",
      height: "0",
      minHeight: "0",
    });
    copy.value = field.value.slice(0, caret) + /^\S*/.exec(field.value.slice(caret))[0];
    field.after(copy);
    var style = getComputedStyle(copy);
    var bottom = copy.scrollHeight;
    var top = bottom - parseFloat(style.paddingBottom) - parseFloat(style.lineHeight);
    copy.remove();
    field.scrollTop = Math.max(Math.min(field.scrollTop, top), bottom - field.clientHeight);
  }

  /* Called while the field's height is auto, which is one line: the room and the message box are
     then measured in one state, and with the inputs at their lowest. */
  function compactMessageHeight(wanted) {
    var t = S.terminal;
    var room = t && terminalRoom();
    var rows = room && TerminalSize.leastHeight(room, terminalCell(t));
    if (!rows) return wanted;
    return PageLayout.messageBoxHeight({
      wanted: wanted,
      line: $("message-text").offsetHeight,
      taken: $("message-box").getBoundingClientRect().height,
      room: room.height,
      rows: rows,
    });
  }

  function growMessageBox() {
    sizeMessageBox();
    rescaleTerminalSoon();
  }

  function emptyMessageBox() {
    var field = $("message-text");
    field.value = "";
    field.style.height = "";
  }

  function sendMessage() {
    var t = S.terminal;
    var field = $("message-text");
    if (!t || !t.connected || S.sending || S.intake.isBusy()) return;
    var images = t.line ? S.pending.list() : [];
    if (field.value === "" && !images.length) return;
    clearFinishedStatus();
    if (images.length || (t.line && t.line.isBusy())) {
      S.sending = true;
      holdPendingImages(true);
      enableControlInputs(true);
      t.line.send(images, field.value);
      return;
    }
    sendText(t, field.value);
    field.value = "";
    growMessageBox();
  }

  function sendText(t, text) {
    sendInput(t, JSON.stringify({ type: "message", text: text }));
  }

  /* xterm.js's legacy key encoder reads keyCode and which, which the KeyboardEvent constructor
     ignores. */
  function pressKey(t, spec) {
    var event = new KeyboardEvent("keydown", {
      key: spec.key,
      code: spec.code,
      shiftKey: spec.shiftKey === true,
      ctrlKey: spec.ctrlKey === true,
      bubbles: true,
      cancelable: true,
    });
    Object.defineProperty(event, "keyCode", { value: spec.keyCode });
    Object.defineProperty(event, "which", { value: spec.keyCode });
    t.term.textarea.dispatchEvent(event);
  }

  /* Pressing these buttons must not move the focus, or the on-screen keyboard would open or
     close with them. */
  function keepFocus(e) {
    e.preventDefault();
  }

  function buildMessageBox() {
    $("message-box").append(
      h("textarea", {
        id: "message-text",
        class: "field",
        rows: "1",
        placeholder: "Message to the session",
        "aria-label": "Message to the session",
        oninput: growMessageBox,
        onfocus: growMessageBox,
        onblur: growMessageBox,
        onkeydown: function (e) {
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && !e.isComposing) {
            e.preventDefault();
            sendMessage();
          }
        },
      }),
      h("button", {
        type: "button",
        class: "btn primary",
        id: "message-send",
        title: "Send (Ctrl+Enter)",
        disabled: true,
        text: "Send",
        onpointerdown: keepFocus,
        onclick: sendMessage,
      }),
    );
  }

  function buildKeyRow() {
    append(
      $("key-row"),
      KEYS.map(function (spec) {
        return h("button", {
          type: "button",
          class: "btn",
          "aria-label": spec.name,
          disabled: true,
          text: spec.label,
          onpointerdown: keepFocus,
          onclick: function () {
            if (S.terminal && S.terminal.connected) pressKey(S.terminal, spec);
          },
        });
      }),
    );
  }

  function sendTerminal(t, data) {
    if (t.connected) t.socket.send(data);
  }

  /* For everything that can change the session's prompt, except the path of an image. */
  function sendInput(t, data) {
    sendTerminal(t, data);
    if (t.line) t.line.wrote();
  }

  /* ---------- images ---------- */

  function buildImageControls() {
    var field = h("input", {
      type: "file",
      id: "image-field",
      multiple: true,
      hidden: true,
      onchange: function () {
        if (!S.pickerStale) giveImages("button", Array.from(field.files));
        field.value = "";
      },
    });
    $("message-box").insertBefore(
      h(
        "button",
        {
          type: "button",
          class: "btn",
          id: "image-add",
          "aria-label": "Add images",
          title: "Add images",
          disabled: true,
          hidden: true,
          onpointerdown: keepFocus,
          onclick: function () {
            S.pickerStale = false;
            field.click();
          },
        },
        icon("image"),
      ),
      $("message-text"),
    );
    $("control-live").append(field);
    $("image-status").append(
      h("span", { class: "mark ok", hidden: true }, icon("disc")),
      h("span", { class: "image-status-text", onpointerdown: keepFocus }),
      h(
        "button",
        {
          type: "button",
          class: "btn quiet",
          "aria-label": "Close",
          hidden: true,
          onpointerdown: keepFocus,
          onclick: clearFinishedStatus,
        },
        icon("close"),
      ),
    );
  }

  /* The button is there only for a session that takes images. */
  function renderImageButton(session) {
    $("image-add").hidden = !S.images || !session || session.images !== true;
    $("image-field").accept = S.images ? S.images.types.join(",") : "";
  }

  /* The line in which images and the message sent with them go into the prompt of `t`. */
  function openImageLine(t) {
    return new ImageAttach.ImageLine(
      {
        readiness: function () {
          if (!t.connected) return "disconnected";
          if (!t.queue.isIdle() || !t.size.isSettled()) return "wait";
          return t.term.modes.bracketedPasteMode ? "ready" : "noPaste";
        },
        read: function () {
          return ImageAttach.readPrompt(t.term.buffer.active);
        },
        upload: function (entry, done) {
          S.pending.sending(entry.id);
          renderPendingImages();
          uploadImage(t.sid, entry.image, done);
        },
        paste: function (path) {
          t.pastingPath = true;
          try {
            t.term.paste(path);
          } finally {
            t.pastingPath = false;
          }
        },
        /* Not sendInput(): neither changes the prompt. */
        hold: function () {
          sendTerminal(t, JSON.stringify({ type: "holdPrompt" }));
        },
        release: function () {
          sendTerminal(t, JSON.stringify({ type: "releasePrompt" }));
        },
        sendMessage: function (text) {
          sendText(t, text);
        },
        pressEnter: function () {
          pressKey(t, ENTER);
        },
        taken: function (entry) {
          var removed = S.pending.remove(entry.id);
          renderPendingImages();
          return removed;
        },
        kept: function (entries, reason) {
          S.pending.keep(entries, reason);
          renderPendingImages();
        },
        status: showImageStatus,
        ended: function (sent) {
          S.sending = false;
          enableControlInputs(t.connected);
          /* Read-only since the Send began, so it holds just what was sent. */
          if (sent) $("message-text").value = "";
        },
        idle: function () {
          holdPendingImages(false);
        },
      },
      {
        now: function () {
          return performance.now();
        },
        setTimeout: function (callback, ms) {
          return setTimeout(callback, ms);
        },
        clearTimeout: function (timer) {
          clearTimeout(timer);
        },
      },
    );
  }

  /* The images on their way become pending ones, which showControl() then keeps for the session or
     drops. */
  function closeImageLine(t) {
    if (!t.line) return;
    var dropped = t.line.drop();
    S.pending.keep(dropped.images, dropped.reason);
    t.line = null;
    S.sending = false;
    if (S.statusUnderWay) showImageStatus(null);
    renderPendingImages();
    holdPendingImages(false);
  }

  /* Calls `done(refusal)` or `done(null, path)`. */
  function uploadImage(sid, image, done) {
    var reader = new FileReader();
    reader.onerror = function () {
      done(ImageAttach.SENTENCES.unreadable);
    };
    reader.onload = function () {
      var data = reader.result.slice(reader.result.indexOf(",") + 1);
      sendForReply(sessionPath(sid) + "/images", { data: data }).then(
        function (reply) {
          var path = reply.ok && str(reply.body && reply.body.path);
          if (path) done(null, path);
          else done(str(reply.body && reply.body.error) || "HTTP " + reply.status);
        },
        function () {
          done("Could not reach the board. Try again.");
        },
      );
    };
    reader.readAsDataURL(image);
  }

  /* Whether an image given to the terminal `t` gets an answer: it goes into the session, or, from a
     session that has not registered yet, a refusal. Otherwise pastes and drops are the browser's. */
  function answersImages(t) {
    return !!t && (!!t.line || (!!S.images && startingName(t.sid) !== null));
  }

  /* `transfer` is a paste's or a drop's DataTransfer. */
  function handedOver(transfer, dropped) {
    return ImageAttach.handedOver(
      { text: transfer.getData("text/plain"), files: Array.from(transfer.files) },
      dropped,
    );
  }

  function stopEvent(e) {
    e.preventDefault();
    e.stopPropagation();
  }

  function pasteIntoTerminal(e) {
    var t = S.terminal;
    if (!answersImages(t) || !e.clipboardData) return;
    var handed = handedOver(e.clipboardData, false);
    var action = t.pasteKey ? t.pasteKey.pasted(handed.kind) : handed.kind;
    if (action !== "images" && action !== "ignore") return;
    stopEvent(e);
    if (action === "images") giveImages("terminal", handed.images);
  }

  function pasteIntoMessageBox(e) {
    if (!answersImages(S.terminal) || !e.clipboardData) return;
    var handed = handedOver(e.clipboardData, false);
    if (handed.kind !== "images") return;
    stopEvent(e);
    giveImages("message-box", handed.images);
  }

  /* Takes files dragged onto `zone`, never dragged text. A drop without images is taken too, or the
     browser would leave the page to open the file. */
  function takeDrops(zone, from) {
    function takes(e) {
      return (
        answersImages(S.terminal) && Array.from(e.dataTransfer.types).indexOf("Files") >= 0
      );
    }
    zone.addEventListener("dragover", function (e) {
      if (!takes(e)) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = "copy";
      zone.classList.toggle("drop-target", !!S.terminal.line);
    });
    zone.addEventListener("dragleave", function (e) {
      if (!zone.contains(e.relatedTarget)) zone.classList.remove("drop-target");
    });
    zone.addEventListener("drop", function (e) {
      zone.classList.remove("drop-target");
      if (!takes(e)) return;
      stopEvent(e);
      var images = handedOver(e.dataTransfer, true).images;
      if (images.length) giveImages(from, images);
    });
  }

  /* The one way in for images, whether pasted, dropped or chosen. `from` is as
     ImageAttach.destination() takes it, and is judged now, not when the images are ready. */
  function giveImages(from, files) {
    var t = S.terminal;
    clearFinishedStatus();
    if (t && !t.line) {
      refuseImages([ImageAttach.SENTENCES.notRegistered]);
      return;
    }
    var field = $("message-text");
    var destination = ImageAttach.destination({
      from: from,
      messageFocused: document.activeElement === field,
      messageText: field.value,
      pending: S.pending.list().length,
    });
    S.intake.give(files, function (images, refusals) {
      /* A session followed to its new id has a new terminal and line; as with images already in
         the line, those not yet in the prompt then wait at the message box. */
      if (destination === "prompt" && t && t === S.terminal) pasteImages(t, images);
      else if (S.pending.add(images).length)
        refusals = refusals.concat(ImageAttach.SENTENCES.tooMany);
      renderPendingImages();
      if (refusals.length) refuseImages(refusals);
    });
    enableControlInputs(!!t && t.connected);
  }

  function pasteImages(t, images) {
    if (!images.length) return;
    holdPendingImages(true);
    t.line.pasteImages(
      images.map(function (image) {
        return S.pending.enter(image);
      }),
    );
  }

  /* Calls `done(refusal)` or `done(null, image)` with the image in the form the server takes. */
  function prepareImage(file, done) {
    var limits = S.images;
    file
      .arrayBuffer()
      .then(function (data) {
        var form = ImageAttach.sendForm(new Uint8Array(data), limits);
        if (form === "asIs") return file;
        /* Under the file's name, which its card shows. */
        return madeSmaller(file).then(function (smaller) {
          return new File([smaller], file.name, { type: smaller.type });
        });
      })
      .then(
        function (image) {
          if (ImageAttach.fits(image.size, limits)) done(null, image);
          else done(ImageAttach.SENTENCES.tooLarge);
        },
        function () {
          done(ImageAttach.SENTENCES.unreadable);
        },
      );
  }

  function madeSmaller(file) {
    return createImageBitmap(file).then(function (bitmap) {
      var size = ImageAttach.drawnSize(bitmap.width, bitmap.height);
      var canvas = document.createElement("canvas");
      canvas.width = size.width;
      canvas.height = size.height;
      var context = canvas.getContext("2d");
      /* A JPEG has no transparency, and without this it would turn black. */
      context.fillStyle = "#fff";
      context.fillRect(0, 0, size.width, size.height);
      context.imageSmoothingQuality = "high";
      context.drawImage(bitmap, 0, 0, size.width, size.height);
      bitmap.close();
      return new Promise(function (resolve, reject) {
        canvas.toBlob(
          function (blob) {
            /* Frees the pixels now rather than at the next garbage collection. */
            canvas.width = canvas.height = 0;
            if (blob) resolve(blob);
            else reject(new Error("the canvas gave no JPEG"));
          },
          "image/jpeg",
          0.9,
        );
      });
    });
  }

  /* A refusal must outlast the sentences about images under way, also those that start after it. */
  function refuseImages(sentences) {
    S.imageRefusals = Array.from(new Set(S.imageRefusals.concat(sentences)));
    if (!S.statusUnderWay) showImageStatus(null);
  }

  /* Null clears the status line. A sentence about work still under way cannot be closed. */
  function showImageStatus(sentence, underWay) {
    var line = $("image-status");
    if (!underWay) {
      sentence = (sentence ? [sentence] : []).concat(S.imageRefusals).join(" · ");
    }
    S.statusUnderWay = !!sentence && !!underWay;
    var appears = line.classList.contains("shown") !== !!sentence;
    var text = line.querySelector(".image-status-text");
    line.classList.toggle("shown", !!sentence);
    line.querySelector(".mark").hidden = !S.statusUnderWay;
    text.textContent = sentence || "";
    text.scrollTop = 0;
    line.querySelector("button").hidden = !sentence || S.statusUnderWay;
    fitImageStatus();
    /* In the flow, a line that comes or goes changes the terminal's room. */
    if (appears && wrap().classList.contains("short-upright")) rescaleTerminalSoon();
  }

  /* Keeps the status line within what is seen above its lower edge. A text that does not fit
     scrolls, and only then does the line take the pointer and the focus from the terminal under
     it. */
  function fitImageStatus() {
    var line = $("image-status");
    var text = line.querySelector(".image-status-text");
    if (!text) return;
    var shown = line.classList.contains("shown");
    var room = "";
    if (shown) {
      room =
        PageLayout.statusRoom({
          viewTop: $("control").getBoundingClientRect().top,
          covered: $("phone-bar").getBoundingClientRect().bottom,
          bottom: line.getBoundingClientRect().bottom,
        }) + "px";
    }
    writeProperty(line, "max-height", room);
    var scrolls = shown && text.scrollHeight > text.clientHeight;
    line.classList.toggle("scrolls", scrolls);
    if (scrolls) text.tabIndex = 0;
    else text.removeAttribute("tabindex");
  }

  function clearFinishedStatus() {
    if (S.statusUnderWay) return;
    S.imageRefusals = [];
    showImageStatus(null);
  }

  /* Updated in place by the entries' ids, so that nothing under a finger or the focus is
     replaced. */
  function renderPendingImages() {
    var row = $("pending-images");
    var entries = S.pending.list();
    var had = row.children.length > 0;
    var nodes = new Map();
    Array.from(row.children).forEach(function (node) {
      nodes.set(Number(node.dataset.id), node);
    });
    var shown = entries.map(function (entry) {
      var node = nodes.get(entry.id) || pendingImageNode(entry);
      nodes.delete(entry.id);
      return node;
    });
    nodes.forEach(function (node) {
      URL.revokeObjectURL(node.querySelector("img").src);
      node.remove();
    });
    shown.forEach(function (node, at) {
      describePendingImage(node, entries[at], at + 1);
      if (row.children[at] !== node) row.insertBefore(node, row.children[at] || null);
    });
    enableControlInputs(!!S.terminal && S.terminal.connected);
    if (had !== entries.length > 0) rescaleTerminalSoon();
  }

  function pendingImageNode(entry) {
    return h(
      "div",
      { class: "pending-image", role: "listitem", "data-id": entry.id },
      h("img", { src: URL.createObjectURL(entry.image), alt: "" }),
      h(
        "span",
        { class: "pending-text" },
        h("span", { class: "pending-name" }),
        h(
          "span",
          { class: "pending-state", "aria-hidden": "true" },
          h("span", { class: "mark" }),
          h("span", { class: "pending-state-words" }),
        ),
        h("span", { class: "visually-hidden" }),
      ),
      h(
        "button",
        {
          type: "button",
          class: "btn quiet pending-remove",
          onpointerdown: keepFocus,
          onclick: function () {
            S.pending.remove(entry.id);
            renderPendingImages();
          },
        },
        icon("close"),
      ),
    );
  }

  /* The mark of each state of a pending image: its icon and its tone. */
  var PENDING_MARKS = {
    waiting: { icon: "ring", tone: "" },
    sending: { icon: "disc", tone: " ok" },
    failed: { icon: "cross", tone: " bad" },
  };

  function describePendingImage(node, entry, position) {
    var state =
      entry.state === "failed"
        ? "failed: " + entry.reason
        : entry.state === "sending"
          ? "being sent"
          : "waiting";
    var described = "Image " + position + ", " + state;
    var name = node.querySelector(".pending-name");
    if (node.dataset.state !== entry.state) {
      var mark = node.querySelector(".mark");
      mark.className = "mark" + PENDING_MARKS[entry.state].tone;
      mark.replaceChildren(icon(PENDING_MARKS[entry.state].icon));
      node.dataset.state = entry.state;
    }
    writeText(name, entry.image.name || "Image " + position);
    name.title = name.textContent;
    writeText(node.querySelector(".pending-state-words"), state);
    node.querySelector(".pending-state").title = described;
    node.querySelector(".visually-hidden").textContent = described;
    node.querySelector("button").setAttribute("aria-label", "Remove image " + position);
  }

  function dropPendingImages() {
    S.pickerStale = true;
    S.intake.drop();
    S.imageRefusals = [];
    S.pendingHeld = false;
    S.pendingPlacement = null;
    S.pending.clear();
    showImageStatus(null);
    renderPendingImages();
    /* At once, so that a terminal opened next is measured without the row. */
    placePendingImages();
  }

  /* While held, the room the row and the message box take stays as it is, even once they are
     empty. */
  function holdPendingImages(held) {
    S.pendingHeld = held;
    if (!held) growMessageBox();
  }

  function visibleHeight() {
    return window.visualViewport ? window.visualViewport.height : window.innerHeight;
  }

  /* Whether the row was last placed in the viewport as it is now. */
  function placedInThisViewport() {
    var placed = S.pendingPlacement;
    return !!placed && placed.width === window.innerWidth && placed.height === visibleHeight();
  }

  function placePendingImages() {
    showPendingRow(pendingPlacement());
  }

  /* Shows the row where `placement` says and then runs `sizeInputs`, if given. A row that comes,
     goes or moves can change the page's height. One that stays does not, so the lists are not
     measured at every key typed. */
  function showPendingRow(placement, sizeInputs) {
    var row = $("pending-images");
    var hidden = placement.place === "none";
    var over = placement.place === "over";
    S.pendingPlacement = placement;
    function show() {
      row.hidden = hidden;
      row.classList.toggle("over", over);
      if (sizeInputs) sizeInputs();
    }
    if (row.hidden === hidden && row.classList.contains("over") === over) show();
    else keepPlace(show);
    fitImageStatus();
  }

  /* Where PageLayout.pendingRow() puts the row. In the compact view the message box must be one
     line high here. */
  function pendingPlacement() {
    var row = $("pending-images");
    var inputs = row.parentNode;
    var frame = $("terminal-frame");
    var style = getComputedStyle(frame);
    var gap = parseFloat(getComputedStyle(inputs).rowGap) || 0;
    var inFlow = !row.hidden && !row.classList.contains("over");
    return PageLayout.pendingRow(S.pendingPlacement, {
      images: S.pending.list().length,
      held: S.pendingHeld,
      compact: S.compact,
      width: window.innerWidth,
      height: visibleHeight(),
      above:
        frame.getBoundingClientRect().top -
        $("control").getBoundingClientRect().top +
        $("phone-bar").offsetHeight +
        (frame.offsetHeight - frame.clientHeight) +
        parseFloat(style.paddingTop) +
        parseFloat(style.paddingBottom),
      inputs: inputs.getBoundingClientRect().height - (inFlow ? row.offsetHeight + gap : 0),
      row: parseFloat(cssValue("--pending-height")) + gap,
    });
  }

  function terminalMessage(t, text) {
    var frame;
    try {
      frame = JSON.parse(text);
    } catch (e) {
      return;
    }
    if (!frame || typeof frame !== "object") return;
    if (frame.type === "reset") t.queue.reset();
    else if (frame.type === "size" && frame.cols >= 1 && frame.rows >= 1)
      t.queue.size(frame.cols, frame.rows);
    else if (frame.type === "responder") t.queue.responder(frame.responder === true);
    else if (frame.type === "ended") {
      dropTerminalSocket(t);
      if (startingName(t.sid) !== null) {
        startingTerminalEnded(t, frame.exitCode);
        return;
      }
      S.terminalEnded = t.sid;
      showTerminalState(t, { line: "Ended" });
      render();
    }
  }

  /* The terminal keeps its last screen, which may say why the program ended. */
  function startingTerminalEnded(t, exitCode) {
    var shown = S.startingShown;
    if (!shown || shown.session.id !== t.sid) return;
    shown.ended = { exitCode: typeof exitCode === "number" ? exitCode : null };
    followStarting(null);
  }

  function forgetTerminalEnd() {
    var session = sessionOf(S.terminalEnded);
    if (!session || !session.live) S.terminalEnded = null;
  }

  /* The session host sends terminal queries only to the responder, yet a query already on its
     way when this viewer stops being the responder still arrives, so the emulator answers only
     while this viewer is the responder. The queries are those the session host filters. */
  function answerQueriesOnlyAsResponder(t) {
    var parser = t.term.parser;
    function swallow() {
      return !t.responder;
    }
    function swallowWhen(test) {
      return function (params) {
        return test(params) && swallow();
      };
    }
    function bare(params) {
      return params.length === 0 || (params.length === 1 && params[0] === 0);
    }
    function any() {
      return true;
    }
    function windowReport(params) {
      return [11, 13, 14, 15, 16, 18, 19, 20, 21].indexOf(params[0]) >= 0;
    }
    function parameterReport(params) {
      return bare(params) || (params.length === 1 && params[0] === 1);
    }
    [
      [{ final: "c" }, bare],
      [{ prefix: ">", final: "c" }, bare],
      [{ prefix: "=", final: "c" }, bare],
      [{ final: "n" }, any],
      [{ prefix: "?", final: "n" }, any],
      [{ intermediates: "$", final: "p" }, any],
      [{ prefix: "?", intermediates: "$", final: "p" }, any],
      [{ prefix: "?", final: "u" }, bare],
      [{ prefix: ">", final: "q" }, bare],
      [{ final: "t" }, windowReport],
      [{ final: "x" }, parameterReport],
      [{ prefix: "?", final: "m" }, any],
    ].forEach(function (query) {
      parser.registerCsiHandler(query[0], swallowWhen(query[1]));
    });
    parser.registerEscHandler({ final: "Z" }, swallow);
    parser.registerDcsHandler({ intermediates: "$", final: "q" }, swallow);
    parser.registerDcsHandler({ intermediates: "+", final: "q" }, swallow);
    [4, 5, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 52].forEach(function (ident) {
      parser.registerOscHandler(ident, function (data) {
        return data.split(";").pop() === "?" && swallow();
      });
    });
  }

  /* The room PageLayout.terminalPlace() leaves the terminal. */
  function terminalRoom() {
    var frame = $("terminal-frame");
    var box = frame.getBoundingClientRect();
    var style = getComputedStyle(frame);
    var place = PageLayout.terminalPlace({
      compact: S.compact,
      visibleHeight: visibleHeight(),
      scrollY: scrollerOf($("control")).scrollTop,
      view: $("control").getBoundingClientRect(),
      frame: box,
      inputsHeight: document.querySelector(".control-input").getBoundingClientRect().height,
      contentBottom: $("control-live").getBoundingClientRect().bottom,
      bottomGap: CONTROL_BOTTOM_GAP,
    });
    return TerminalSize.room({
      width: frame.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight),
      viewportTop: place.viewportTop,
      viewportHeight: place.viewportHeight,
      frameTop: place.frameTop,
      below: place.below,
      frameBorders: frame.offsetHeight - frame.clientHeight,
      framePadding: parseFloat(style.paddingTop) + parseFloat(style.paddingBottom),
    });
  }

  /* One cell of the terminal at scale 1, or null while it has no size. */
  function terminalCell(t) {
    var screen = t.term.element.querySelector(".xterm-screen");
    var cell = {
      width: cellWidth(t.term.options.fontSize, t.term.options.fontFamily),
      height: screen.offsetHeight / t.term.rows,
    };
    return cell.width && cell.height ? cell : null;
  }

  /* The terminal size the page's room holds, or null. */
  function fittingSize(t) {
    return TerminalSize.fit(terminalRoom(), terminalCell(t));
  }

  /* The terminal keeps the session size and is scaled down to the room it has, but not below the
     height of the fewest rows the page asks for. offsetWidth and offsetHeight ignore the
     transform. Where the room is lower than that, the compact view cuts the frame to the room, so
     that the message box and the key row stay in view; elsewhere the page scrolls. */
  function rescaleTerminal(t) {
    var rendered = t.term.element;
    var room = terminalRoom();
    if (!room || !rendered || !rendered.offsetWidth || !rendered.offsetHeight) return;
    var height = Math.max(
      room.height,
      (TERMINAL_MIN_ROWS * rendered.offsetHeight) / t.term.rows,
    );
    var scale = Math.min(room.width / rendered.offsetWidth, height / rendered.offsetHeight, 1);
    t.scale = scale;
    t.frameRoom = S.compact ? room.height : Infinity;
    placeTerminal(t);
  }

  /* Gives the frame its height, and moves the terminal up in a frame lower than itself so that
     the cursor's row shows. */
  function placeTerminal(t) {
    var drawn = t.term.element.offsetHeight * t.scale;
    var buffer = t.term.buffer.active;
    var row = buffer.baseY + buffer.cursorY - buffer.viewportY;
    var shownRow = Math.max(0, Math.min(row, t.term.rows - 1));
    var frame = PageLayout.terminalFrame({
      room: t.frameRoom,
      drawn: drawn,
      cursorBottom: ((shownRow + 1) * drawn) / t.term.rows,
    });
    t.cut = frame.height < drawn;
    t.scaled.style.transform =
      (frame.shift ? "translateY(" + -frame.shift + "px) " : "") + "scale(" + t.scale + ")";
    $("terminal-frame").style.height = frame.height + "px";
  }

  /* A finger dragged over the terminal becomes one line-mode wheel event on its screen per row of
     travel, which xterm.js scrolls by or reports to the program, as it does a mouse wheel: a
     program that reports the mouse gets one wheel report per row. The terminal is scaled, so the
     finger's distance is counted in the terminal's own pixels. xterm.js's own touch handling
     would scroll a second time, at the wrong cell when scaled, and cancels the touch, so a tap
     would give no click; the touch events therefore stop at the frame. */
  function startTerminalTouch(e) {
    e.stopPropagation();
    S.touch =
      e.touches.length === 1
        ? { x: e.touches[0].clientX, y: e.touches[0].clientY, pending: 0, travelled: 0 }
        : null;
  }

  function moveTerminalTouch(e) {
    e.stopPropagation();
    var t = S.terminal;
    var drag = S.touch;
    if (!t || !drag || e.touches.length !== 1) {
      S.touch = null;
      return;
    }
    var touch = e.touches[0];
    var up = drag.y - touch.clientY;
    var across = drag.x - touch.clientX;
    drag.x = touch.clientX;
    drag.y = touch.clientY;
    drag.travelled += Math.abs(up) + Math.abs(across);
    if (Math.abs(up) < Math.abs(across)) return;
    e.preventDefault();
    drag.pending += up / t.scale;
    var screen = t.term.element.querySelector(".xterm-screen");
    var point = unscaledPoint(t, touch.clientX, touch.clientY);
    var step = screen.offsetHeight / t.term.rows;
    if (!step) return;
    while (Math.abs(drag.pending) >= step) {
      var sign = drag.pending > 0 ? 1 : -1;
      drag.pending -= sign * step;
      /* A line-mode delta of one is exactly one report to a program that reports the mouse. The
         viewport scrolls by wheelDelta where the browser has it, which keeps its rate per pixel
         of travel, and Chrome derives a constructed event's from delta with the opposite sign to
         a real one's. */
      screen.dispatchEvent(
        new WheelEvent("wheel", {
          deltaY: sign,
          deltaMode: WheelEvent.DOM_DELTA_LINE,
          wheelDeltaY: -sign * step,
          clientX: point.x,
          clientY: point.y,
          bubbles: true,
          cancelable: true,
        }),
      );
    }
  }

  /* A tap focuses the terminal, which opens the on-screen keyboard; a drag does not, and must
     not end in a click either. */
  function endTerminalTouch(e) {
    e.stopPropagation();
    var drag = S.touch;
    S.touch = null;
    if (!drag) return;
    if (drag.travelled >= TERMINAL_TAP_SLOP) e.preventDefault();
    else if (e.type === "touchend" && S.terminal) S.terminal.term.focus();
  }

  /* Where a point on the scaled terminal lies on the unscaled one. */
  function unscaledPoint(t, clientX, clientY) {
    var r = t.term.element.querySelector(".xterm-screen").getBoundingClientRect();
    return { x: r.left + (clientX - r.left) / t.scale, y: r.top + (clientY - r.top) / t.scale };
  }

  function unscalePointerEvent(e) {
    if (!e.isTrusted) return;
    var held = S.terminalButtonHeld && (e.type === "mousemove" || e.type === "mouseup");
    if (e.type === "mouseup") S.terminalButtonHeld = false;
    var t = S.terminal;
    if (!t || t.scale >= 1) return;
    if (!held && !t.term.element.contains(e.target)) return;
    if (e.type === "mousedown") S.terminalButtonHeld = true;
    e.stopImmediatePropagation();
    var point = unscaledPoint(t, e.clientX, e.clientY);
    var init = {
      bubbles: e.bubbles,
      cancelable: e.cancelable,
      composed: e.composed,
      view: e.view,
      detail: e.detail,
      screenX: e.screenX,
      screenY: e.screenY,
      clientX: point.x,
      clientY: point.y,
      ctrlKey: e.ctrlKey,
      shiftKey: e.shiftKey,
      altKey: e.altKey,
      metaKey: e.metaKey,
      button: e.button,
      buttons: e.buttons,
      relatedTarget: e.relatedTarget,
    };
    var copy;
    if (e.type === "wheel") {
      init.deltaX = e.deltaX;
      init.deltaY = e.deltaY;
      init.deltaZ = e.deltaZ;
      init.deltaMode = e.deltaMode;
      /* Constructed, wheelDelta would not match the original's; see moveTerminalTouch. */
      init.wheelDeltaX = e.wheelDeltaX;
      init.wheelDeltaY = e.wheelDeltaY;
      copy = new WheelEvent(e.type, init);
    } else {
      copy = new MouseEvent(e.type, init);
    }
    if (!e.target.dispatchEvent(copy)) e.preventDefault();
  }

  function renderUnreadable(drawn) {
    return [
      h("h1", { text: drawn.title }),
      h(
        "div",
        { class: "state-line" },
        signBeside("bad"),
        h("span", { class: "state-label", text: "This board could not be read" }),
      ),
      h("p", { class: "goal", text: "Why: " + drawn.why }),
      h("p", {
        class: "goal",
        text: "The other sessions are not affected. The board server's log has the details.",
      }),
      h(
        "div",
        { class: "state-line" },
        drawn.ended
          ? h("span", { class: "chip", text: "Session ended" })
          : h("span", { class: "chip accent", text: "Claude Code is running" }),
      ),
    ];
  }

  /* ---------- the frame of a view ---------- */

  /* The frame that every custom view and the items stand in, as a part of the Decisions view.
     `frame` has its `key` and `props`, the `head` as {mark, title, count, notes, open}, what to do
     on a `fold`, and the parts of the `body`, which a folded frame hides. Optional are `tools`,
     which builds what stands with the head, `empty`, the sentence where there is nothing to show,
     and `headIsRow`, whether the head can be what keeps the page in place. */
  function framePart(frame) {
    var titleId = frame.key + "/title";
    var head = {
      key: frame.key + "/head",
      mark: frame.head.mark,
      isRow: frame.headIsRow,
      build: function () {
        return frameHead(frame, titleId);
      },
      rewrite: function (el) {
        writeFrameHead(el, frame.head);
      },
    };
    var tools = frame.tools && { key: frame.key + "/tools", mark: "", build: frame.tools };
    var empty = frame.empty && {
      key: frame.key + "/empty",
      mark: frame.empty,
      build: function () {
        return h("p", { class: "empty view-empty", text: frame.empty });
      },
    };
    var body = [empty].concat(frame.body).filter(Boolean);
    body.forEach(function (part) {
      part.hidden = !frame.head.open;
    });
    return {
      key: frame.key,
      mark: "",
      children: [head, tools].filter(Boolean).concat(body),
      build: function () {
        return h("section", Object.assign({ "aria-labelledby": titleId }, frame.props));
      },
    };
  }

  function frameHead(frame, titleId) {
    var el = h(
      "div",
      { class: "view-head" },
      h(
        "h2",
        null,
        h(
          "button",
          {
            class: "view-fold",
            type: "button",
            id: frame.key + "/fold",
            onclick: function (e) {
              frame.fold(e.currentTarget.getAttribute("aria-expanded") !== "true");
            },
          },
          h(
            "span",
            { class: "view-title" },
            h("span", { id: titleId }),
            " ",
            h("span", { class: "view-count" }),
          ),
          icon("fold"),
        ),
      ),
      h("div", { class: "view-summary" }),
    );
    writeFrameHead(el, frame.head);
    return el;
  }

  /* Its button stays, and with it the focus and a press that has begun. */
  function writeFrameHead(el, head) {
    var title = el.querySelector(".view-title");
    var count = title.querySelector(".view-count");
    var summary = el.querySelector(".view-summary");
    writeAttribute(el.querySelector(".view-fold"), "aria-expanded", String(head.open));
    writeText(title.firstChild, head.title);
    writeText(count, head.count == null ? "" : head.count);
    count.hidden = head.count == null;
    summary.replaceChildren();
    append(
      summary,
      head.notes.map(function (note) {
        return h(
          "span",
          { class: note.tone ? "hint " + note.tone : "hint" },
          note.tone ? signBeside(note.tone) : null,
          note.text + " ",
          sinceLabel(note.since),
        );
      }),
    );
    summary.hidden = !summary.firstChild;
  }

  /* The user's own folding, like changeFold(). It lasts as long as the page. */
  function foldItems(open) {
    if (!searchTerms().length) S.itemsFolded = !open;
    draw(function (change) {
      change();
    });
  }

  function openItems() {
    if (S.lists && S.itemsFolded) foldItems(true);
  }

  /* A group of the items with an empty list. The list's rows, the count and whether a collapsed
     group is open are written by updateLists(). */
  function section(id, label, list) {
    return h(
      "section",
      { class: "group", "aria-labelledby": id },
      h("div", { class: "group-head" }, h("h3", { id: id, text: label }), h("span", { class: "n" })),
      list,
    );
  }

  /* A group that is closed until the user opens it, which is remembered under `openKey` of the
     state. A search opens it without that being remembered. */
  function collapsed(toggleId, label, openKey, list) {
    var sid = S.sid;
    return h(
      "details",
      {
        class: "group",
        ontoggle: function (e) {
          if (!S.query.trim() && S.sid === sid) S[openKey] = e.target.open;
          markCursor();
        },
      },
      h(
        "summary",
        { class: "group-head", id: toggleId },
        h("h3", { text: label }),
        h("span", { class: "n" }),
        icon("fold"),
      ),
      list,
    );
  }

  /* Its buttons are for the session it was drawn for: while a redraw is held back another one may
     be selected. */
  function renderFoot() {
    var sid = S.sid;
    return h(
      "div",
      { class: "foot" },
      h(
        "div",
        { class: "acts" },
        S.confirmArchive === sid
          ? [
              h("button", {
                class: "btn quiet",
                type: "button",
                id: "archive-keep",
                text: "Keep",
                onclick: function () {
                  S.confirmArchive = null;
                  render();
                },
              }),
              h("button", {
                class: "btn quiet danger",
                type: "button",
                id: "archive-confirm",
                text: "Archive this session",
                onclick: function () {
                  var session = sessionOf(sid);
                  if (session) archive(session);
                },
              }),
            ]
          : h("button", {
              class: "btn quiet",
              type: "button",
              id: "archive",
              text: "Archive session",
              onclick: function () {
                S.confirmArchive = sid;
                render();
              },
            }),
      ),
    );
  }

  /* ---------- custom views ---------- */

  /* The view modules that the Decisions view of `session` draws, from top to bottom. */
  function viewsOf(session) {
    return Views.compose(session, Views.registered());
  }

  function viewKey(sid, view) {
    return sid + "/view/" + view.name;
  }

  /* The session as a view module reads it. */
  function withItems(session) {
    return Object.assign({}, session, { items: S.itemsBy[session.id] || [] });
  }

  /* The view as it is to be drawn now, or null where it is not, see Views.framed(). */
  function framedView(session, view) {
    var held = S.details[viewKey(session.id, view)];
    return Views.framed(view, {
      session: withItems(session),
      detail: held ? held.detail : null,
      memory: S.folds[view.name] || [],
      terms: searchTerms(),
    });
  }

  /* A custom view as a part of the Decisions view, or null where it is not drawn. */
  function viewPart(session, view) {
    var frame = framedView(session, view);
    if (!frame) return null;
    var key = viewKey(session.id, view);
    var head = frame.rows[0];
    var rows = frame.rows.slice(1);
    var empty = rows.filter(function (row) {
      return row.key === Views.FRAME_KEYS.empty;
    })[0];
    return framePart({
      key: key,
      props: { class: "view custom-view", "data-view": view.name },
      head: Object.assign({ mark: head.rowMark }, head),
      headIsRow: true,
      fold: function (open) {
        changeFold(session.id, view, head.key, open);
      },
      empty: empty && empty.text,
      body:
        empty || !rows.length
          ? []
          : [
              {
                key: key + "/rows",
                mark: "",
                children: rows.map(function (row) {
                  return row.itemId === undefined
                    ? viewRow(session.id, view, row)
                    : viewItemRow(session.id, view, row);
                }),
                build: function () {
                  return h("ul", { class: "list track" });
                },
              },
            ],
    });
  }

  /* A row that is no item: it has no number, and the keyboard cursor passes it over. */
  function viewRow(sid, view, row) {
    var key = viewKey(sid, view) + "/" + row.key;
    function build() {
      return view.draw(row, viewTools({ sid: sid, view: view, row: row, id: key }));
    }
    return {
      key: key,
      mark: row.rowMark,
      isRow: true,
      build: build,
      rewrite: function (el) {
        rewriteViewRow(el, build());
      },
    };
  }

  /* The row of an item. The mark is also of the item, because the page adds controls of its own to
     what the module draws, see itemRow(). */
  function viewItemRow(sid, view, row) {
    var key = SessionFollow.itemKey(sid, row.itemId);
    var item = itemOf(sid, row.itemId);
    return {
      key: key,
      mark: S.writing[key]
        ? ListUpdate.rowMark({ item: item, writing: true })
        : JSON.stringify([row.rowMark, ListUpdate.rowMark({ item: item })]),
      isRow: true,
      number: row.number,
      item: item,
      build: function () {
        return view.draw(
          row,
          viewTools({ sid: sid, view: view, row: row, id: "it-" + row.itemId }),
        );
      },
    };
  }

  function itemOf(sid, id) {
    return (S.itemsBy[sid] || []).filter(function (item) {
      return item.id === id;
    })[0];
  }

  /* Writes a row that is drawn anew into the element of the old one. Its button stays, and with it
     the focus and a press that has begun. */
  function rewriteViewRow(el, fresh) {
    var button = el.querySelector(":scope > button.fold");
    var next = fresh.querySelector(":scope > button.fold");
    el.className = fresh.className;
    if (!button || !next) {
      el.replaceChildren.apply(el, Array.from(fresh.childNodes));
      return;
    }
    writeAttribute(button, "aria-expanded", next.getAttribute("aria-expanded"));
    button.replaceChildren.apply(button, Array.from(next.childNodes));
    button.nextSibling.replaceWith(next.nextSibling);
  }

  /* All that a view module may draw with, for the one row at `place`. */
  function viewTools(place) {
    var links = 0;
    return {
      element: h,
      /* The text alone where `url` is no web address. The id keeps the focus on the link when the
         row is drawn anew. */
      link: function (url, text) {
        links += 1;
        return /^https?:\/\//.test(url)
          ? outsideLink(url, text, place.id + "/link/" + links)
          : text;
      },
      /* `sign` is for the eye alone. */
      chip: function (tone, text, sign) {
        return h(
          "span",
          { class: tone ? "chip " + tone : "chip" },
          sign ? chipSign(sign) : null,
          sign ? " " + text : text,
        );
      },
      time: sinceLabel,
      pullRequestChips: pullRequestChips,
      row: function (options, name, facts) {
        return foldingRow(place, options, name, facts);
      },
      itemRow: function (itemId, options, body) {
        return itemRow(itemOf(place.sid, itemId), options, body);
      },
    };
  }

  /* A row that is no item: its name, which is the button that folds what is below it where it is
     `foldable`, and the facts under the name. A `nested` row belongs to the one above it. */
  function foldingRow(place, options, name, facts) {
    var head = options.foldable
      ? h("button", {
          class: "fold",
          type: "button",
          id: place.id + "/fold",
          "aria-expanded": String(options.open),
          onclick: function (e) {
            changeFold(
              place.sid,
              place.view,
              place.row.key,
              e.currentTarget.getAttribute("aria-expanded") !== "true",
            );
          },
        })
      : h("div", { class: "fold" });
    append(head, name);
    if (options.foldable) head.append(icon("fold"));
    var below = h("div", { class: "row" }, facts);
    below.hidden = !below.firstChild;
    return h("li", { id: place.id, class: options.nested ? "nested" : null }, head, below);
  }

  /* The row of an item: what the module draws of it, and the controls that every item has.
     `options` has the `number`, whether the row is `gone`, and the `delivery` of what was sent
     about the item, as ItemRules.answerDelivery() gives it. */
  function itemRow(item, options, body) {
    var delivery = options.delivery;
    var busy = !!S.writing[SessionFollow.itemKey(S.sid, item.id)];
    return row(
      item,
      options.number,
      options.gone ? "gone" : null,
      h(
        "div",
        { class: "body" },
        body,
        commandBlockElements(item),
        delivery
          ? h(
              "div",
              { class: "row" },
              deliveryHint(delivery),
              sendAgainButton(item, delivery, busy),
              refusalLine(),
            )
          : null,
        idButton(item),
      ),
    );
  }

  /* How long ago `iso` was, with the whole time on hover; null where it is no time. */
  function sinceLabel(iso) {
    return ago(iso)
      ? timeLabel(iso, {
          class: "since",
          title: new Date(iso).toLocaleString(),
        })
      : null;
  }

  /* The user's own folding: the pressed row stays and what is below it moves, so the place is not
     kept. `sid` is the session the row was drawn from, which may no longer be the selected one, and
     `open` the opposite of what the button showed. A search has every fold open and remembers
     nothing. */
  function changeFold(sid, view, key, open) {
    var session = sessionOf(sid);
    var frame = session && !searchTerms().length ? framedView(session, view) : null;
    var row =
      frame &&
      frame.rows.filter(function (candidate) {
        return candidate.key === key;
      })[0];
    if (row && row.open !== open) {
      S.folds[view.name] = Views.toggled(
        S.folds[view.name] || [],
        frame.scope,
        key,
        row.defaultOpen,
      );
      storeFolds(view, frame.scope);
    }
    draw(function (change) {
      change();
    });
  }

  function readStoredFolds() {
    Views.registered().forEach(function (view) {
      if (view.folds) S.folds[view.name] = Views.readFolds(storedValue(view.folds));
    });
  }

  /* Another tab may have stored folds of other scopes since this one read them. */
  function storeFolds(view, scope) {
    if (!view.folds) return;
    var stored = storedValue(view.folds);
    if (stored !== null)
      S.folds[view.name] = Views.mergedFolds(
        Views.readFolds(stored),
        S.folds[view.name],
        scope,
      );
    storeValue(view.folds, Views.foldsText(S.folds[view.name]));
  }

  /* The stamp of the detail that the board speaks of for a view of session `sid`, or null where
     there is none to ask for. */
  function detailStamp(sid, view) {
    var session = sessionOf(sid);
    if (!view.detail || viewsOf(session).indexOf(view) < 0) return null;
    var summary = view.summary(withItems(session));
    return summary === null ? null : view.detail.stamp(summary);
  }

  /* Whether the view is unfolded and the detail held is not the one the board speaks of. */
  function lacksDetail(session, view) {
    var key = viewKey(session.id, view);
    var stamp = detailStamp(session.id, view);
    if (stamp === null || S.detailsFailed[key]) return false;
    var held = S.details[key];
    if (held && (held.detail.stamp === stamp || held.askedFor === stamp)) return false;
    return framedView(session, view).rows[0].open;
  }

  /* Asks for the detail that a view on screen lacks. One request is on its way at a time, and after
     a failed one the next poll asks again. */
  function askForDetail() {
    var session = currentSession();
    if (S.detailRequest || !session || !S.lists || document.hidden || S.query.trim()) return;
    var view = viewsOf(session).filter(function (candidate) {
      return lacksDetail(session, candidate);
    })[0];
    if (!view) return;
    var key = viewKey(session.id, view);
    var request = {
      sid: session.id,
      view: view,
      askedFor: detailStamp(session.id, view),
    };
    S.detailRequest = request;
    getJson(view.detail.url(session))
      .then(function (detail) {
        if (!detail || typeof detail.stamp !== "string") throw new Error("not a detail");
        S.details[key] = Object.assign(request, { detail: detail });
      })
      .catch(function () {
        S.detailsFailed[key] = true;
      })
      .then(function () {
        S.detailRequest = null;
        if (request.sid === S.sid && !S.detailsFailed[key]) requestRender();
        askForDetail();
      });
  }

  /* A detail can be newer than the summary it was asked for. It then counts as the summary's until
     that changes: `askedFor` is the stamp of the summary while it does, else null. */
  function reviewDetails() {
    Object.keys(S.details).forEach(function (key) {
      var held = S.details[key];
      if (detailStamp(held.sid, held.view) === null) delete S.details[key];
      else reviewAskedFor(held);
    });
    if (S.detailRequest) reviewAskedFor(S.detailRequest);
  }

  function reviewAskedFor(asked) {
    if (detailStamp(asked.sid, asked.view) !== asked.askedFor) asked.askedFor = null;
  }

  /* The rows wanted for `entries`, each an item with its number. */
  function wantedRows(entries, renderEntry) {
    return entries.map(function (entry) {
      var item = entry.item;
      var key = SessionFollow.itemKey(S.sid, item.id);
      return {
        key: key,
        mark: ListUpdate.rowMark({
          item: item,
          delivery: answerShown(item),
          writing: S.writing[key],
          editing: S.editing[key],
        }),
        isRow: true,
        number: entry.n,
        item: item,
        build: function () {
          return renderEntry(entry);
        },
      };
    });
  }

  /* The mirrored items of the session on screen that the search finds, as entries of "Needs
     you". `openable` is whether the row has the button to the Control view. */
  function mirroredEntries() {
    var session = currentSession();
    var ended = isEnded(session);
    var open = MirroredItems.open(session, ended);
    var live = controlState(session) === "live";
    return MirroredItems.listed(session, ended)
      .filter(function (item) {
        return found(MirroredItems.searchText(item));
      })
      .map(function (item) {
        var waits = open.indexOf(item) >= 0;
        return {
          item: Object.assign({}, item, { openable: waits && live }),
          n: "•",
          mirrored: true,
          waits: waits,
        };
      });
  }

  /* What the two columns of the Decisions view are to have, each as its `children` from top to
     bottom: the custom views, then the items with what stands below them. A child is
     `{ key, mark, build }`; a part that holds others has them as its own `children`. Where its
     heading shows a number it has that `count`, where it can be closed, whether it is to be `open`,
     and where a folded frame hides it, whether it is `hidden`. */
  function wantedParts() {
    var numbered = ItemRules.numbered(openActionsAndDecisions(), matches);
    var mirrored = mirroredEntries();
    var queue = mirrored.concat(numbered);
    /* An ended mirrored item stays in the list for a while and no longer counts. */
    var queueCount =
      numbered.length +
      mirrored.filter(function (entry) {
        return entry.waits;
      }).length;
    var prs = ItemRules.pullRequests(S.items, matches);
    var waiting = S.items
      .filter(function (i) {
        return i.kind === "waiting" && isOpen(i) && matches(i);
      })
      .sort(ItemRules.byOrder)
      .map(function (item) {
        return { item: item, n: "•" };
      });
    var rowsOfViews = Views.itemKinds(Views.registered());
    var done = S.items
      .filter(function (i) {
        return (
          i.kind !== "pr" &&
          rowsOfViews.indexOf(i.kind) < 0 &&
          !isOpen(i) &&
          matches(i)
        );
      })
      .sort(function (a, b) {
        return str(b.resolvedAt).localeCompare(str(a.resolvedAt));
      })
      .map(function (item) {
        return { item: item, n: item.status === "dropped" ? "×" : "✓" };
      });
    var searching = !!S.query.trim();
    var session = currentSession();
    var views = viewsOf(session)
      .map(function (view) {
        return viewPart(session, view);
      })
      .filter(Boolean);
    var groups = [];

    /* `count` is what the heading shows, when that is not every row. */
    function addList(key, entries, renderEntry, build, openKey, count) {
      if (!entries.length) return;
      var part = {
        key: key,
        mark: "",
        children: wantedRows(entries, renderEntry),
        count: count === undefined ? entries.length : count,
        build: build,
      };
      if (openKey) part.open = S[openKey] || searching;
      groups.push(part);
    }

    addList(
      "queue",
      queue,
      renderNeedsYou,
      function () {
        return section("h-queue", "Needs you", h("ol", { class: "list queue" }));
      },
      undefined,
      queueCount,
    );
    addList("prs", prs.toMerge, renderPr, function () {
      return section(
        "h-prs",
        "Pull requests, in merge order",
        h("ol", { class: "list track" }),
      );
    });
    addList(
      "prs-finished",
      prs.finished,
      renderPr,
      function () {
        return collapsed(
          "finished-prs-toggle",
          "Merged and closed",
          "finishedPrsOpen",
          h("ul", { class: "list track" }),
        );
      },
      "finishedPrsOpen",
    );
    addList("waiting", waiting, renderWaiting, function () {
      return section("h-wait", "Waiting on others", h("ul", { class: "list track" }));
    });
    addList(
      "done",
      done,
      renderDone,
      function () {
        return collapsed(
          "done-toggle",
          "Done",
          "doneOpen",
          h("ul", { class: "list track" }),
        );
      },
      "doneOpen",
    );
    var empty = null;
    if (!searching && !queue.length) empty = "Nothing needs you right now.";
    if (searching && !groups.length) empty = "No items match “" + S.query.trim() + "”.";
    var open = !S.itemsFolded || searching;
    var items = framePart({
      key: "items",
      props: { class: "view" },
      head: {
        mark: JSON.stringify([queueCount, open]),
        title: "Items",
        count: queueCount,
        notes: [],
        open: open,
      },
      fold: foldItems,
      tools: searchTools,
      empty: empty,
      body: groups,
    });
    var foot = {
      key: "foot",
      mark: JSON.stringify(S.confirmArchive === S.sid),
      build: renderFoot,
    };
    return [{ children: views }, { children: [items, foot] }];
  }

  /* Turns the children of `parent`, recorded in `drawn`, into the `wanted` ones. A child that stays
     as it is keeps its element and is not touched; one with a `rewrite` keeps it also when its mark
     changes, and is written anew. Gives the new record and the steps taken. */
  function updateChildren(parent, drawn, wanted) {
    var children = Object.create(null);
    var goal = Object.create(null);
    drawn.forEach(function (child) {
      children[child.key] = child;
    });
    wanted.forEach(function (child) {
      goal[child.key] = child;
    });
    var steps = ListUpdate.steps(drawn, wanted);
    steps.forEach(function (step) {
      var old = children[step.key];
      if (step.type === "remove") {
        old.el.remove();
        return;
      }
      var next = goal[step.key];
      if (step.type === "replace" && next.rewrite) {
        next.rewrite(old.el);
        old.mark = next.mark;
        return;
      }
      if (step.type !== "move") children[step.key] = drawnChild(next);
      var el = children[step.key].el;
      if (step.type === "replace") old.el.replaceWith(el);
      else parent.insertBefore(el, step.before === null ? null : children[step.before].el);
    });
    return {
      steps: steps,
      drawn: wanted.map(function (child) {
        return children[child.key];
      }),
    };
  }

  /* The record of a child that is built now. Its own children go into its `.list`, or into the
     element itself where it has none. */
  function drawnChild(wanted) {
    var el = wanted.build();
    return {
      key: wanted.key,
      mark: wanted.mark,
      item: wanted.item,
      isRow: wanted.isRow,
      el: el,
      list: wanted.children ? el.querySelector(".list") || el : null,
      children: wanted.children ? [] : null,
    };
  }

  /* Brings the lists on the page up to date; nothing else puts a part or a row there or takes one
     off. The columns are the same two whether they stand beside or under one another, so that
     changes no list. Gives the steps it applied. */
  function updateLists() {
    var columns = S.lists.columns;
    var wanted = wantedParts();
    var steps = columns.reduce(function (steps, column, index) {
      return steps.concat(updateBelow(column, wanted[index].children));
    }, []);
    /* Only now is every id on the page once. */
    columns.forEach(function (column, index) {
      writeValuesBelow(column, wanted[index].children);
    });
    return steps;
  }

  /* Turns all that is below `part` into what is `wanted` there. Gives the steps applied, with one
     for every row that went with a part taken off. */
  function updateBelow(part, wanted) {
    var before = part.children;
    var update = updateChildren(part.list, before, wanted);
    var steps = update.steps;
    part.children = update.drawn;
    before.forEach(function (child) {
      if (child.children && part.children.indexOf(child) < 0)
        steps = steps.concat(ListUpdate.steps(rowsBelow([child], true), []));
    });
    wanted.forEach(function (want, index) {
      if (want.children)
        steps = steps.concat(updateBelow(part.children[index], want.children));
    });
    return steps;
  }

  function writeValuesBelow(part, wanted) {
    wanted.forEach(function (want, index) {
      var child = part.children[index];
      if ("count" in want) writeText(child.el.querySelector(".n"), want.count);
      if ("open" in want && child.el.open !== want.open) child.el.open = want.open;
      if ("hidden" in want && child.el.hidden !== want.hidden) child.el.hidden = want.hidden;
      if (want.children) {
        writeValuesBelow(child, want.children);
        return;
      }
      if (child.item) {
        writeNumber(child.el, want.number);
        writeCopyLabels(child.item);
        writeFold(child.el);
      }
      child.el.querySelectorAll("[data-ts]").forEach(writeTimeLabel);
    });
  }

  function keyHint(keys, label) {
    return h(
      "span",
      null,
      keys.map(function (k) {
        return [h("kbd", { text: k }), " "];
      }),
      label,
    );
  }

  function agoLabel(iso, stale) {
    var text = ago(iso);
    if (!text) return "";
    return "Updated " + text + (stale ? ", may be out of date" : "");
  }

  function timeLabel(iso, props) {
    var el = h("span", props);
    writeTime(el, iso);
    return el;
  }

  function writeTime(el, iso) {
    writeAttribute(el, "data-ts", str(iso));
    writeTimeLabel(el);
  }

  function writeTimeLabel(el) {
    var iso = el.getAttribute("data-ts");
    var text = el.classList.contains("ago")
      ? agoLabel(iso, el.hasAttribute("data-stale"))
      : ago(iso);
    writeText(el, text);
  }

  function writeText(el, text) {
    if (el.textContent !== String(text)) el.textContent = text;
  }

  function writeAttribute(el, name, value) {
    if (el.getAttribute(name) !== value) el.setAttribute(name, value);
  }

  function writeProperty(el, name, value) {
    if (el.style.getPropertyValue(name) !== value) el.style.setProperty(name, value);
  }

  function writeNumber(rowEl, number) {
    writeText(rowEl.querySelector(".ord"), number);
  }

  function writeCopyLabel(button, control) {
    var copied = S.copied && S.copied.sid === S.lists.sid ? S.copied.key : null;
    var label = ItemRules.copyLabel(copied, control);
    writeText(button.querySelector(".idc-text") || button, label.text);
    if (label.name) writeAttribute(button, "aria-label", label.name);
  }

  /* `item` is the one the row was built from, so that the labels fit what the row shows. */
  function writeCopyLabels(item) {
    [
      ItemRules.idControl(item),
      ItemRules.answerControl(item),
      agentControlOf(S.sid, item),
    ]
      .concat(ItemRules.blockControls(item))
      .forEach(function (control) {
        var button = $(control.key);
        if (button) writeCopyLabel(button, control);
      });
  }

  /* One list entry. Rows are the stops of the keyboard cursor. */
  function row(item, number, cls, body) {
    var el = h(
      "li",
      {
        id: "it-" + item.id,
        "data-item": item.id,
        "data-session": S.sid,
        class: cls,
        tabindex: "-1",
      },
      h("span", { class: "ord", "aria-hidden": "true" }),
      body,
    );
    writeNumber(el, number);
    return el;
  }

  /* A row of the page's own lists, which folds to its title line. `line` is what stands there and
     `name` says in the fold button's name which item it is. */
  function foldingItem(item, number, cls, line, name, detail) {
    return row(
      item,
      number,
      cls,
      h(
        "div",
        { class: "body" },
        h(
          "div",
          { class: "row-line" },
          h("div", { class: "row-title" }, line),
          h(
            "button",
            {
              class: "row-fold",
              type: "button",
              id: "fold-" + item.id,
              "aria-label": "Details of " + name,
              "aria-expanded": "true",
              onclick: function (e) {
                var button = e.currentTarget;
                /* A search has every item open and remembers nothing. */
                if (!searchTerms().length)
                  setFold(rowOf(button), button.getAttribute("aria-expanded") !== "true");
              },
            },
            icon("fold"),
          ),
        ),
        h("div", { class: "row-detail" }, detail),
      ),
    );
  }

  /* Folding is kept in memory only, so it is written on the row rather than built into it. */
  function writeFold(rowEl) {
    var button = rowEl.querySelector(".row-fold");
    if (!button) return;
    var open = !!searchTerms().length || !S.folded[rowKey(rowEl)];
    writeAttribute(button, "aria-expanded", String(open));
    rowEl.querySelector(".row-detail").hidden = !open;
  }

  function setFold(rowEl, open) {
    var key = rowKey(rowEl);
    if (open) delete S.folded[key];
    else S.folded[key] = true;
    keepPlace(function () {
      writeFold(rowEl);
    });
  }

  /* A paragraph of free text, its line breaks kept, behind an optional prefix on its first line;
     null when there is no text. */
  function freeParagraph(value, prefix) {
    var text = ItemRules.freeText(value);
    return text
      ? h("p", { class: "why" }, prefix ? h("b", { text: prefix }) : null, text)
      : null;
  }

  function context(item) {
    return [
      freeParagraph(item.why),
      freeParagraph(item.unblocks, "Unblocks: "),
      link(item.url, linkName(item)),
    ];
  }

  function claudeNote(item) {
    return freeParagraph(item.note, "Claude: ");
  }

  function agentNote(u) {
    return u.by === "agent" ? freeParagraph(u.note, "Agent: ") : null;
  }

  function idButton(item) {
    var control = ItemRules.idControl(item);
    var button = h(
      "button",
      {
        class: "idc",
        type: "button",
        id: control.key,
        title: control.idle.name,
        onclick: function (e) {
          var current = itemAt(e.currentTarget);
          if (current)
            copyControl(
              rowOf(e.currentTarget),
              ItemRules.idControl(current),
              "The id could not be copied to the clipboard.",
            );
        },
      },
      h("span", { class: "idc-text" }),
      icon("copy"),
    );
    writeCopyLabel(button, control);
    return button;
  }

  function agentControlOf(sid, item) {
    return ItemRules.agentControl(item, {
      link: safeUrl(item.url),
      doneCommand: ItemRules.doneCommand(S.command, sid, item.id),
    });
  }

  function agentButton(item) {
    var control = agentControlOf(S.sid, item);
    var button = h("button", {
      class: "btn small",
      type: "button",
      id: control.key,
      title: "Copy this task as a prompt for an agent, which then marks it done here",
      onclick: function (e) {
        var rowEl = rowOf(e.currentTarget);
        var current = itemAt(rowEl);
        if (current)
          copyControl(
            rowEl,
            agentControlOf(rowEl.getAttribute("data-session"), current),
            "The task could not be copied to the clipboard.",
          );
      },
    });
    writeCopyLabel(button, control);
    return button;
  }

  function commandBlockElements(item) {
    return ItemRules.blockControls(item).map(function (control, index) {
      var button = h("button", {
        class: "btn small",
        type: "button",
        id: control.key,
        onclick: function (e) {
          var current = itemAt(e.currentTarget);
          var block = current && ItemRules.blockControls(current)[index];
          if (block)
            copyControl(
              rowOf(e.currentTarget),
              block,
              "The command could not be copied to the clipboard.",
            );
        },
      });
      writeCopyLabel(button, control);
      return h(
        "div",
        { class: "cmd" },
        h(
          "div",
          { class: "cmd-head" },
          control.label
            ? h("span", { class: "cmd-label", text: control.label })
            : null,
          button,
        ),
        /* The id keeps the focus on the block across a render. */
        h("pre", { id: control.key + "-text", tabindex: "0", text: control.text }),
      );
    });
  }

  function deliveryHint(delivery, given) {
    return h("span", {
      class: "hint " + delivery.tone,
      text: given ? given + " " + delivery.text : delivery.text,
    });
  }

  /* What the item's row shows of the user's answer: the delivery, null where it shows the answer
     controls or has nothing to say, and whether it offers to close the decision. */
  function answerShown(item) {
    var changing = isOpen(item) && S.editing[SessionFollow.itemKey(S.sid, item.id)];
    var delivery = changing
      ? null
      : ItemRules.answerDelivery(item, currentSession());
    return {
      delivery: delivery,
      close: ItemRules.offersClose(item, delivery),
    };
  }

  function sendAgainButton(item, delivery, busy) {
    if (!delivery.sendAgain) return null;
    return h("button", {
      class: "btn quiet",
      type: "button",
      id: "rsnd-" + item.id,
      disabled: busy,
      text: "Send again",
      onclick: function (e) {
        save(rowOf(e.currentTarget), { sendAgain: true });
      },
    });
  }

  function closeButton(item, busy) {
    return h("button", {
      class: "btn quiet",
      type: "button",
      id: "cls-" + item.id,
      disabled: busy,
      text: "Close",
      "aria-label": "Close without answering",
      onclick: function (e) {
        var rowEl = rowOf(e.currentTarget);
        save(rowEl, { close: true }, function () {
          delete S.editing[rowKey(rowEl)];
        });
      },
    });
  }

  /* Where a row says why what its button asked for was refused. */
  function refusalLine() {
    return h("span", { class: "hint bad unsaved beside", hidden: true });
  }

  function answerButton(item) {
    var control = ItemRules.answerControl(item);
    var button = h("button", {
      class: "btn quiet",
      type: "button",
      id: control.key,
      onclick: function (e) {
        var current = itemAt(e.currentTarget);
        if (current)
          copyControl(
            rowOf(e.currentTarget),
            ItemRules.answerControl(current),
            "The answer could not be copied to the clipboard.",
          );
      },
    });
    writeCopyLabel(button, control);
    return button;
  }

  function renderNeedsYou(entry) {
    return entry.mirrored ? renderMirrored(entry) : renderQueueItem(entry);
  }

  /* A dialog open in the session's terminal, or one that just ended. It is answered there, so the
     row has no controls of a stored item. */
  function renderMirrored(entry) {
    var item = entry.item;
    var shown = MirroredItems.lines(item);
    /* A dialog without a title of its own is headed by its first question. */
    var headline = shown.title || shown.questions[0].question;
    return foldingItem(
      item,
      entry.n,
      shown.ending.length ? "gone" : "needs",
      [
        h("span", { class: "chip", text: "In the terminal" }),
        h("span", { class: "title", text: headline }),
      ],
      headline,
      [
        shown.questions.map(function (asked, index) {
          return askedQuestion(asked, !shown.title && index === 0);
        }),
        shown.subagent ? h("p", { class: "hint", text: shown.subagent }) : null,
        shown.ending.map(function (line) {
          return h("p", { class: "why", text: line });
        }),
        item.openable ? openControlButton(item) : null,
      ],
    );
  }

  /* `headed` is that the question already stands on the title line. */
  function askedQuestion(asked, headed) {
    return h(
      "div",
      { class: "asked" },
      headed ? null : h("span", { class: "title", text: asked.question }),
      asked.options.length
        ? h(
            "ul",
            { class: "choices" },
            asked.options.map(function (option) {
              return h(
                "li",
                null,
                h("span", { text: option.label }),
                option.description
                  ? h("span", { class: "det", text: option.description })
                  : null,
              );
            }),
          )
        : null,
    );
  }

  function openControlButton(item) {
    return h(
      "div",
      { class: "row" },
      h("button", {
        class: "btn",
        type: "button",
        /* The id keeps the focus on the button across a render. */
        id: "open-control-" + item.id,
        "data-open-control": true,
        text: "Open Control view",
        onclick: function (e) {
          openControlOf(rowOf(e.currentTarget));
        },
      }),
    );
  }

  function renderQueueItem(entry) {
    var item = entry.item;
    var busy = !!S.writing[SessionFollow.itemKey(S.sid, item.id)];
    var u = user(item);
    var shown = answerShown(item);
    if (item.kind === "decision")
      return foldingItem(
        item,
        entry.n,
        ItemRules.handedBack(item) ? null : "needs",
        [
          h("span", { class: "chip", text: "Decision" }),
          h("span", { class: "title", text: str(item.title) }),
        ],
        str(item.title),
        decisionDetail(item, shown, busy),
      );
    return foldingItem(
      item,
      entry.n,
      u.done ? "handed" : "needs",
      h(
        "label",
        { class: "check" },
        h(
          "span",
          { class: "tick" },
          h("input", {
            type: "checkbox",
            id: "chk-" + item.id,
            checked: !!u.done,
            disabled: busy,
            onchange: function (e) {
              var box = e.currentTarget;
              save(rowOf(box), ItemRules.tick(itemAt(box), box.checked));
            },
          }),
          icon("check"),
        ),
        h("span", { class: "title", text: str(item.title) }),
      ),
      str(item.title),
      [
        context(item),
        claudeNote(item),
        agentNote(u),
        commandBlockElements(item),
        shown.delivery
          ? [
              h(
                "div",
                { class: "row" },
                deliveryHint(
                  shown.delivery,
                  u.by === "agent" ? "Marked done by an agent." : "Marked done.",
                ),
                sendAgainButton(item, shown.delivery, busy),
                refusalLine(),
              ),
              idButton(item),
            ]
          : h("div", { class: "row" }, agentButton(item), idButton(item)),
      ],
    );
  }

  function decisionDetail(item, shown, busy) {
    var delivery = shown.delivery;
    var detail = [context(item), claudeNote(item), commandBlockElements(item)];
    if (delivery)
      return detail.concat(
        h(
          "div",
          { class: "picked" },
          h("b", { text: "Your answer: " }),
          str(user(item).answer),
        ),
        h(
          "div",
          { class: "row" },
          deliveryHint(delivery, "Saved."),
          answerButton(item),
          h("button", {
            class: "btn quiet",
            type: "button",
            id: "chg-" + item.id,
            "data-choice": true,
            text: "Change",
            onclick: function (e) {
              S.editing[rowKey(rowOf(e.currentTarget))] = true;
              render();
            },
          }),
          sendAgainButton(item, delivery, busy),
          shown.close ? closeButton(item, busy) : null,
          idButton(item),
          refusalLine(),
        ),
      );
    var options = ItemRules.options(item);
    return detail.concat([
      options.length
        ? h(
            "div",
            { class: "options" },
            options.map(function (option, index) {
              return h(
                "button",
                {
                  class: "opt",
                  type: "button",
                  id: "opt-" + item.id + "-" + index,
                  "data-choice": true,
                  disabled: busy,
                  onclick: function (e) {
                    var rowEl = rowOf(e.currentTarget);
                    var place = placeOf(rowEl);
                    if (place.missing || ItemRules.hasOption(place.item, index, option))
                      saveAnswer(rowEl, option.label);
                  },
                },
                h("span", { class: "lab", text: option.label }),
                option.detail
                  ? h("span", { class: "det", text: option.detail })
                  : null,
                option.label && option.label === str(item.recommended)
                  ? h("span", {
                      class: "chip rec",
                      text: "Claude recommends this",
                    })
                  : null,
              );
            }),
          )
        : null,
      h(
        "form",
        {
          class: "answer",
          onsubmit: function (e) {
            e.preventDefault();
            var text = e.currentTarget.querySelector("input").value.trim();
            if (text) saveAnswer(rowOf(e.currentTarget), text);
          },
        },
        h("input", {
          type: "text",
          class: "field",
          id: "ans-" + item.id,
          "data-choice": true,
          placeholder: options.length
            ? "Or type a different answer"
            : "Type your answer",
          "aria-label": "Your answer",
          value: str(S.drafts[SessionFollow.itemKey(S.sid, item.id)]),
          disabled: busy,
          oninput: function (e) {
            S.drafts[rowKey(rowOf(e.currentTarget))] = e.currentTarget.value;
          },
        }),
        h("button", {
          class: "btn primary",
          type: "submit",
          id: "sub-" + item.id,
          disabled: busy,
          text: "Save answer",
        }),
        h("span", { class: "hint bad unsaved", hidden: true }),
      ),
      shown.close
        ? h(
            "div",
            { class: "row" },
            closeButton(item, busy),
            idButton(item),
            refusalLine(),
          )
        : idButton(item),
    ]);
  }

  /* Until the answer is saved the draft is kept and the focus stays in the form, which holds the
     redraw back, so a refused answer is still there to be sent again or copied. */
  function saveAnswer(rowEl, text) {
    var key = rowKey(rowEl);
    var draft = S.drafts[key];
    save(rowEl, { answer: text }, function () {
      delete S.editing[key];
      if (S.drafts[key] === draft) delete S.drafts[key];
      if (rowEl.contains(document.activeElement)) rowEl.focus({ preventScroll: true });
    });
  }

  var PR_STATE = {
    draft: ["", "Draft"],
    open: ["accent", "Open"],
    approved: ["ok", "Approved"],
    changes_requested: ["bad", "Changes requested"],
    merged: ["merged", "Merged"],
    closed: ["bad", "Closed"],
  };
  var CHECKS = {
    passing: ["ok", "Checks passing"],
    failing: ["bad", "Checks failing"],
    running: ["warn", "Checks running"],
  };

  function pullRequestChips(prState, checksState, finished) {
    var state = PR_STATE[prState] || ["", str(prState) || "Unknown"];
    var checks = CHECKS[checksState];
    return [
      h("span", { class: "chip " + state[0], text: state[1] }),
      checks && !finished
        ? h("span", { class: "chip " + checks[0], text: checks[1] })
        : null,
    ];
  }

  function renderPr(entry) {
    var item = entry.item;
    var ref = ItemRules.pullRef(item);
    var finished = ItemRules.isFinishedPr(item);
    return foldingItem(
      item,
      entry.n,
      finished ? "gone brief" : "brief",
      [
        item.title ? h("span", { class: "title", text: str(item.title) }) : null,
        h("span", { class: "ref" }, link(item.url, ref) || ref),
        pullRequestChips(item.prState, item.checks, finished),
      ],
      str(item.title) || ref,
      [freeParagraph(item.note), commandBlockElements(item), idButton(item)],
    );
  }

  function renderWaiting(entry) {
    var item = entry.item;
    return foldingItem(
      item,
      entry.n,
      "brief",
      h("span", { class: "title", text: str(item.title) }),
      str(item.title),
      [context(item), commandBlockElements(item), idButton(item)],
    );
  }

  function renderDone(entry) {
    var item = entry.item;
    var u = user(item);
    var delivery = answerShown(item).delivery;
    var answer =
      item.kind === "decision" ? freeParagraph(u.answer, "Decided: ") : null;
    return foldingItem(
      item,
      entry.n,
      "gone brief",
      h("span", { class: "title", text: str(item.title) }),
      str(item.title),
      [
        answer,
        item.kind === "decision" ? freeParagraph(item.note) : null,
        delivery || answer
          ? h(
              "div",
              { class: "row" },
              delivery ? deliveryHint(delivery) : null,
              answer ? answerButton(item) : null,
            )
          : null,
        item.resolvedAt ? timeLabel(item.resolvedAt, { class: "hint" }) : null,
        idButton(item),
      ],
    );
  }

  /* ---------- keyboard ---------- */

  function rows() {
    return [].filter.call(
      $("app").querySelectorAll("[data-item]"),
      function (el) {
        /* A browser may give a row inside a closed <details> an offsetParent all the same. */
        var details = el.closest("details");
        return el.offsetParent !== null && (!details || details.open);
      },
    );
  }

  /* Exactly one row is in the tab order: the cursor, or the first row before there is one. */
  function markCursor() {
    var list = rows();
    var current = list.filter(function (el) {
      return rowKey(el) === S.cursor;
    })[0];
    var stop = current || list[0];
    $("app").querySelectorAll("[data-item]").forEach(function (el) {
      var tabIndex = el === stop ? 0 : -1;
      if (el.tabIndex !== tabIndex) el.tabIndex = tabIndex;
    });
  }

  /* The rows to step onto from elsewhere. Folded items are opened when there is no other. */
  function reachableRows() {
    if (!rows().length) openItems();
    return rows();
  }

  /* The browser centres a row that is out of view, which puts the title of one taller than the
     window above its edge. */
  function focusRow(row) {
    row.focus();
    if (row.getBoundingClientRect().top < areaSeen().top) row.scrollIntoView({ block: "start" });
  }

  function focusCursor() {
    var list = reachableRows();
    var target =
      list.filter(function (el) {
        return el.tabIndex === 0;
      })[0] || list[0];
    if (target) focusRow(target);
  }

  function moveCursor(delta, from) {
    var list = rows();
    if (!from) return focusCursor();
    var next = list[list.indexOf(from) + delta];
    if (next) focusRow(next);
  }

  function rowOf(el) {
    return el.closest("[data-item]");
  }

  /* Where the item of a row is on the board now. While a redraw is held back, the session
     selected may no longer be the one whose rows are on screen, so this goes by the session the
     row was drawn from. */
  function placeOf(rowEl) {
    return SessionFollow.itemPlace({
      sid: rowEl.getAttribute("data-session"),
      itemId: rowEl.getAttribute("data-item"),
      sessions: S.sessions,
      itemsBy: S.itemsBy,
    });
  }

  /* The item of the row an element is in, as the board has it now, or null. A row's handlers ask
     when they are used, so none acts on the item its row was built from. */
  function itemAt(el) {
    return placeOf(rowOf(el)).item;
  }

  /* The row's key in `S.drafts`, `S.editing` and `S.writing`, and as `S.cursor`. */
  function rowKey(rowEl) {
    return SessionFollow.itemKey(
      rowEl.getAttribute("data-session"),
      rowEl.getAttribute("data-item"),
    );
  }

  /* Space on a row: tick an action, step into a decision's choices, or open the Control view from
     a mirrored item. */
  function activate(rowEl) {
    var control = rowEl.querySelector("[data-open-control]");
    if (control) {
      control.click();
      return true;
    }
    var item = placeOf(rowEl).item;
    if (!item || !isOpen(item)) return false;
    if (item.kind === "action") {
      save(rowEl, { done: !user(item).done });
      return true;
    }
    if (item.kind === "decision") {
      setFold(rowEl, true);
      var first = rowEl.querySelector("[data-choice]:not(:disabled)");
      if (first) first.focus();
      return true;
    }
    return false;
  }

  document.addEventListener("focusin", function (e) {
    var rowEl = e.target.closest ? e.target.closest("[data-item]") : null;
    if (!rowEl || !$("app").contains(rowEl)) return;
    S.cursor = rowKey(rowEl);
    markCursor();
  });

  /* ---------- on-screen keyboard ---------- */

  /* The message box counts; the terminal's own textarea, also in the Control view, does not. */
  function isTextEntry(el) {
    return (
      !!el &&
      (el === searchInput ||
        el === $("message-text") ||
        (isTextField(el) && ($("app").contains(el) || $("start-panel").contains(el))))
    );
  }

  /* Only on a touch screen, where a keyboard takes half the view: the page resizes after the
     field has gained focus, so the field is brought back into view on that resize as well. The
     message box is pinned above the keyboard anyway; what comes into view with it is the
     terminal it talks to. */
  function keepFieldInView() {
    var field = document.activeElement;
    if (!isTextEntry(field) || !matchMedia("(pointer: coarse)").matches) return;
    /* The compact view is the visible viewport already; the start form over it scrolls by itself. */
    if (S.compact && !$("start-panel").contains(field)) return;
    if (field === $("message-text"))
      $("terminal-frame").scrollIntoView({ block: "start" });
    else field.scrollIntoView({ block: "center" });
  }

  /* A keyboard that overlays the page instead of resizing it (iOS Safari) covers the bottom of
     the layout viewport; the pinned message box and key row are lifted by what is covered. */
  function followKeyboard() {
    var viewport = window.visualViewport;
    var covered =
      viewport.scale > 1
        ? 0
        : Math.max(0, Math.round(window.innerHeight - viewport.height - viewport.offsetTop));
    document.documentElement.style.setProperty("--keyboard-inset", covered + "px");
  }

  /* The compact Control view is fixed to the visible viewport. */
  function followVisibleViewport() {
    var viewport = window.visualViewport;
    var root = document.documentElement.style;
    root.setProperty("--visible-top", (viewport ? viewport.offsetTop : 0) + "px");
    root.setProperty(
      "--visible-height",
      (viewport ? viewport.height : window.innerHeight) + "px",
    );
    wrap().classList.toggle(
      "short-upright",
      PageLayout.shortUpright({ width: window.innerWidth, height: visibleHeight() }),
    );
  }

  /* Starts the settle time afresh when the window's width or the visible viewport's height is not
     what it was. No event says that they have stopped changing, so the timer's end works out the
     keyboard again. The first measures count as settled. */
  function followViewportSize(width, height) {
    var seen = S.viewportSeen;
    S.viewportSeen = { width: width, height: height };
    if (!seen || (seen.width === width && seen.height === height)) return;
    clearTimeout(S.viewportSettling);
    S.viewportSettling = setTimeout(function () {
      S.viewportSettling = null;
      updateKeyboard();
    }, PageLayout.KEYBOARD_SETTLE_MS);
  }

  /* Works out again whether the on-screen keyboard is open. When that changes, the compact view
     takes the parts it shows with or without the keyboard, and the session is resized to the
     room left once that has settled. The same goes for a keyboard that leaves too little for the bar
     or for more than the part being typed in, and for which part that is. */
  function updateKeyboard() {
    var width = window.innerWidth;
    var height = visibleHeight();
    followViewportSize(width, height);
    var field = document.activeElement;
    var wasOpen = !!S.keyboard && S.keyboard.open;
    var wasLow = S.low;
    var wasSqueezed = S.squeezed;
    var hadMessageFocus = S.messageFocused;
    S.keyboard = PageLayout.nextKeyboard(S.keyboard, {
      finePointer: finePointer.matches,
      textFocused:
        !!field &&
        (field === $("message-text") || (!!S.terminal && field === S.terminal.term.textarea)),
      width: width,
      visibleHeight: height,
      settled: S.viewportSettling === null,
    });
    var room = { keyboardOpen: S.keyboard.open, visibleHeight: height };
    S.low = PageLayout.lowWithKeyboard(room);
    S.squeezed = PageLayout.squeezed(room);
    S.messageFocused = field === $("message-text");
    if (
      S.keyboard.open === wasOpen &&
      S.low === wasLow &&
      S.squeezed === wasSqueezed &&
      !(S.low && S.messageFocused !== hadMessageFocus)
    )
      return;
    showControlMenu(false);
    applyControlParts();
    placeByMeasures();
    revealNewCurrentTab();
    rescaleTerminalSoon();
  }

  document.addEventListener("focusin", function (e) {
    /* The focus given back after a copy is no move of the user's. */
    var from = e.relatedTarget;
    if (from && from.classList.contains("clipboard-buffer")) return;
    keepFieldInView();
  });
  document.addEventListener("focusin", updateKeyboard);
  /* During focusout the focus has not reached the next field yet. */
  document.addEventListener("focusout", function () {
    setTimeout(updateKeyboard, 0);
  });
  finePointer.addEventListener("change", updateKeyboard);
  window.addEventListener("resize", followVisibleViewport);
  window.addEventListener("resize", updateKeyboard);
  if (window.visualViewport) {
    window.visualViewport.addEventListener("resize", followKeyboard);
    window.visualViewport.addEventListener("scroll", followKeyboard);
    window.visualViewport.addEventListener("resize", followVisibleViewport);
    /* After the start form over the compact view has its new height. */
    window.visualViewport.addEventListener("resize", keepFieldInView);
    window.visualViewport.addEventListener("resize", updateKeyboard);
    window.visualViewport.addEventListener("scroll", followVisibleViewport);
  }
  followVisibleViewport();
  updateKeyboard();

  $("sessions-switch").addEventListener("click", function () {
    if (S.pageOpen) closeSessionsPage();
    else openSessionsPage();
  });
  $("control-menu").addEventListener("click", function () {
    showControlMenu(!S.menuOpen);
  });
  /* A tap anywhere but on the menu or its button closes it. */
  document.addEventListener(
    "pointerdown",
    function (e) {
      if (!S.menuOpen) return;
      if ($("control-bar").contains(e.target) || $("control-menu").contains(e.target)) return;
      showControlMenu(false);
    },
    true,
  );
  document.addEventListener("keydown", function (e) {
    if (e.key !== "Escape" || !S.menuOpen || e.defaultPrevented) return;
    e.preventDefault();
    showControlMenu(false);
    $("control-menu").focus();
  });

  document.addEventListener("keydown", function (e) {
    /* The session menu has taken its Escape already. */
    if (e.key === "Escape" && e.defaultPrevented) return;
    if (e.key === "Escape" && S.pageOpen) {
      e.preventDefault();
      closeSessionsPage();
      return;
    }
    /* The page's keys act on what the sessions page covers. */
    if (S.pageOpen) return;
    if ($("control").contains(e.target) || $("control-bar").contains(e.target)) return;
    if (e.key === "Escape" && S.phoneOpen) {
      e.preventDefault();
      closePhonePanel();
      return;
    }
    if (e.key === "Escape" && S.start.form === "shown") {
      e.preventDefault();
      closeStartPanel();
      return;
    }
    if ($("start-panel").contains(e.target)) return;
    if (e.ctrlKey || e.metaKey || e.altKey || S.phase !== "ready") return;
    var t = e.target;
    var tag = t.tagName;
    var search = searchInput;
    var rowEl = t.closest ? t.closest("[data-item]") : null;

    if (tag === "INPUT" && t.type !== "checkbox") {
      if (t === search) {
        if (e.key === "Escape") {
          e.preventDefault();
          if (S.query) setQuery("");
          focusCursor();
        } else if (e.key === "ArrowDown" || e.key === "Enter") {
          e.preventDefault();
          var first = reachableRows()[0];
          if (first) focusRow(first);
        }
      } else if (e.key === "Escape" && rowEl) {
        rowEl.focus();
      }
      return;
    }

    /* In a command block the arrow keys scroll it. */
    if (t.matches(".cmd pre") && e.key.indexOf("Arrow") === 0) return;

    switch (e.key) {
      case "/":
        e.preventDefault();
        openItems();
        search.focus();
        search.select();
        break;
      case "j":
      case "ArrowDown":
        e.preventDefault();
        moveCursor(1, rowEl);
        break;
      case "k":
      case "ArrowUp":
        e.preventDefault();
        moveCursor(-1, rowEl);
        break;
      case "h":
      case "ArrowLeft":
        e.preventDefault();
        stepSession(-1);
        break;
      case "l":
      case "ArrowRight":
        e.preventDefault();
        stepSession(1);
        break;
      case " ":
        if (t === rowEl && activate(rowEl)) e.preventDefault();
        break;
      case "i":
        if (focusBesideTerminal()) e.preventDefault();
        break;
      case "Enter":
        if (t === rowEl) {
          var anchor = rowEl.querySelector("a[href]");
          if (anchor) anchor.click();
        }
        break;
      case "Escape":
        if (rowEl && t !== rowEl) rowEl.focus();
        else if (S.query) setQuery("");
        break;
    }
  });

  /* ---------- browser notifications ---------- */

  function notificationPermission() {
    return "Notification" in window ? Notification.permission : "default";
  }

  function notificationsUnavailable() {
    return PushRules.unavailable({
      secure: window.isSecureContext,
      offered: "Notification" in window,
      permission: notificationPermission(),
      standalone: navigator.standalone,
    });
  }

  /* Which switches are stored as on, by name, whatever the browser's permission is. */
  function storedSwitches() {
    var on = {};
    NOTIFY_SWITCHES.forEach(function (toggle) {
      on[toggle.name] = storedValue(toggle.key) === "on";
    });
    return on;
  }

  /* Which switches are on, by name. */
  function notificationSwitches() {
    var allowed = !notificationsUnavailable() && notificationPermission() === "granted";
    var on = storedSwitches();
    NOTIFY_SWITCHES.forEach(function (toggle) {
      on[toggle.name] = allowed && on[toggle.name];
    });
    return on;
  }

  /* What is said below the switches about push notifications, or "". */
  function pushLine() {
    return S.pushFailure === null
      ? PushRules.hostLine(S.pushHost)
      : PushRules.failureLine(S.pushFailure);
  }

  function showNotificationControl() {
    var reason = notificationsUnavailable();
    var on = notificationSwitches();
    var line = pushLine();
    var state = reason || JSON.stringify([S.notifyAsking, on, line]);
    if (state === S.shownNotify) return;
    S.shownNotify = state;
    var box = $("notify");
    box.replaceChildren();
    box.hidden = false;
    if (reason) {
      box.append(reason);
      return;
    }
    NOTIFY_SWITCHES.forEach(function (toggle) {
      box.append(notificationLine(toggle, on[toggle.name]));
    });
    if (line) box.append(h("div", { text: line }));
  }

  function notificationLine(toggle, on) {
    var action = on ? "Turn off" : "Turn on";
    return h(
      "div",
      {},
      h("span", { text: toggle.label + (on ? "on." : "off.") }),
      h("button", {
        type: "button",
        class: "btn small",
        disabled: S.notifyAsking,
        "aria-label": action + " " + toggle.subject,
        text: action,
        onclick: function () {
          switchNotifications(toggle, !on);
        },
      }),
    );
  }

  function noSwitchOn() {
    var on = storedSwitches();
    return NOTIFY_SWITCHES.every(function (toggle) {
      return !on[toggle.name];
    });
  }

  /* Only switching on asks the browser; switching off leaves its permission alone. */
  function switchNotifications(toggle, on) {
    S.pushFailure = null;
    if (!on) {
      storeValue(toggle.key, null);
      if (noSwitchOn()) storeValue(NOTIFIED_KEY, null);
      if (storedValue(PUSH_DEVICE_KEY) === null) showNotificationControl();
      else carryOutTap(switchPushOff);
      return;
    }
    if (Notification.permission === "granted") {
      storeValue(toggle.key, "on");
      if (pushPossible()) carryOutTap(subscribeByTap);
      else showNotificationControl();
      return;
    }
    carryOutTap(function () {
      return Promise.resolve(Notification.requestPermission()).then(function (result) {
        if (result !== "granted") return;
        storeValue(toggle.key, "on");
        showNotificationControl();
        return pushPossible() ? subscribeByTap() : undefined;
      });
    });
  }

  /* Keeps the buttons disabled until `work` ends, however it ends. It is started at once: a browser
     asks for permission only while it handles the tap. */
  function carryOutTap(work) {
    S.notifyAsking = true;
    showNotificationControl();
    new Promise(function (resolve) {
      resolve(work());
    })
      .catch(function () {})
      .then(function () {
        S.notifyAsking = false;
        showNotificationControl();
      });
  }

  /* ---------- the subscription to push notifications ---------- */

  /* Whether this browser could be subscribed, as far as is known. */
  function pushPossible() {
    return pushOffered() && (!S.pushHost || S.pushHost.maySubscribe === true);
  }

  function pushOffered() {
    return "serviceWorker" in navigator && "PushManager" in window;
  }

  function askPushHost() {
    return getJson("push").then(function (host) {
      S.pushHost = host;
      showNotificationControl();
      return host;
    });
  }

  /* Brings the subscription up to date each time the page is opened. Whatever fails is tried again
     at the next opening. */
  function openPush() {
    if (S.pushOpening || S.notifyAsking) return;
    S.pushOpening = askPushHost()
      .then(updatePush)
      .catch(function () {})
      .then(function () {
        S.pushOpening = null;
        showNotificationControl();
      });
  }

  /* A tap waits for the opening under way, so that the two never change the subscription at once. */
  function afterPushOpening(work) {
    return Promise.resolve(S.pushOpening).then(work);
  }

  function updatePush(host) {
    if (!pushOffered()) return;
    var maySubscribe = host.maySubscribe === true;
    return Promise.resolve(maySubscribe ? registerWorker() : null)
      .then(heldSubscription)
      .then(function (subscription) {
        var step = PushRules.opening({
          device: storedValue(PUSH_DEVICE_KEY),
          on: storedSwitches(),
          permission: notificationPermission(),
          maySubscribe: maySubscribe,
          subscribed: !!subscription,
          sameKey: maySubscribe && madeWithKeyOf(host, subscription),
        });
        if (step === "drop") return dropPush();
        if (step === "subscribe") return subscribePush(host);
        if (step === "check") return checkPush(subscription);
      });
  }

  function subscribeByTap() {
    return afterPushOpening(function () {
      return S.pushHost || askPushHost();
    }).then(function (host) {
      if (host.maySubscribe === true) return subscribePush(host);
    });
  }

  function switchPushOff() {
    return afterPushOpening(function () {
      if (noSwitchOn()) return dropPush();
      return heldSubscription().then(function (subscription) {
        if (subscription) return holdPush(subscription, storedSwitches());
      });
    });
  }

  function registerWorker() {
    return navigator.serviceWorker.register(serverAddress("service-worker.js"), {
      updateViaCache: "none",
    });
  }

  /* The subscription this browser has, or null. */
  function heldSubscription() {
    return navigator.serviceWorker.getRegistration().then(function (registration) {
      return registration ? registration.pushManager.getSubscription() : null;
    });
  }

  function madeWithKeyOf(host, subscription) {
    return (
      !!subscription &&
      PushRules.sameKey(subscription.options.applicationServerKey, host.publicKey)
    );
  }

  /* `promise`, or a failure after PUSH_WAIT_MS: a browser may never settle the ones it is used for,
     and the buttons wait for them. */
  function inTime(promise) {
    return new Promise(function (resolve, reject) {
      var timer = setTimeout(function () {
        reject(new Error("the browser did not answer"));
      }, PUSH_WAIT_MS);
      promise.then(resolve, reject).then(function () {
        clearTimeout(timer);
      });
    });
  }

  /* Subscribes this browser with the key of `host` and has the host hold it. */
  function subscribePush(host) {
    return registerWorker()
      .then(function () {
        return inTime(navigator.serviceWorker.ready);
      })
      .then(function (registration) {
        var manager = registration.pushManager;
        return manager.getSubscription().then(function (subscription) {
          if (madeWithKeyOf(host, subscription)) return subscription;
          return Promise.resolve(subscription && subscription.unsubscribe()).then(function () {
            return inTime(
              manager.subscribe({
                userVisibleOnly: true,
                applicationServerKey: PushRules.keyBytes(host.publicKey),
              }),
            );
          });
        });
      })
      .then(function (subscription) {
        return holdPush(subscription, storedSwitches()).then(function (answer) {
          if (!answer.held) return storePush(subscription);
        });
      })
      .catch(pushFailed);
  }

  function checkPush(subscription) {
    return holdPush(subscription)
      .then(function (answer) {
        var on = storedSwitches();
        var step = PushRules.afterCheck(answer, on);
        if (step === "store") return storePush(subscription);
        if (step === "switch") return holdPush(subscription, on);
      })
      .catch(pushFailed);
  }

  /* Asks whether the host holds the subscription, and with `on` also sets its switches there. */
  function holdPush(subscription, on) {
    return postPush("/check", PushRules.checkRequest(subscription.endpoint, on)).then(
      function (answer) {
        if (answer.held) rememberDevice(answer.id);
        return answer;
      },
    );
  }

  function storePush(subscription) {
    return postPush("", PushRules.storeRequest(subscription, storedSwitches())).then(
      function (answer) {
        rememberDevice(answer.id);
      },
    );
  }

  function rememberDevice(id) {
    storeValue(PUSH_DEVICE_KEY, id);
    S.pushFailure = null;
  }

  /* The host's answer. A failure has the `status` of the refusal, 0 when the host was not reached,
     and its `sentence`. */
  function postPush(path, body) {
    return sendForReply("push/subscriptions" + path, body)
      .catch(function () {
        return { ok: false, status: 0, body: null };
      })
      .then(function (reply) {
        if (reply.ok && reply.body) return reply.body;
        var refusal = new Error("HTTP " + reply.status);
        refusal.status = reply.status;
        refusal.sentence = str(reply.body && reply.body.error);
        throw refusal;
      });
  }

  function pushFailed(error) {
    var device = storedValue(PUSH_DEVICE_KEY);
    var status = typeof error.status === "number" ? error.status : null;
    if (!PushRules.givesUp(device, status)) {
      // A browser that failed is said so here; a host that is away or failing is not.
      if (status === null) S.pushFailure = "";
      return;
    }
    S.pushFailure = str(error.sentence);
    return heldSubscription()
      .then(function (subscription) {
        if (subscription) return subscription.unsubscribe();
      })
      .catch(function () {})
      .then(forgetDevice);
  }

  /* Whatever fails here is passed over: the host removes a subscription that has ended at its next
     send. The id goes last, so that a page closed halfway drops the subscription at its next
     opening. */
  function dropPush() {
    S.pushFailure = null;
    return heldSubscription()
      .then(function (subscription) {
        if (!subscription) return;
        var endpoint = subscription.endpoint;
        return subscription
          .unsubscribe()
          .catch(function () {})
          .then(function () {
            return postPush("/forget", { endpoint: endpoint });
          });
      })
      .catch(function () {})
      .then(forgetDevice);
  }

  function forgetDevice() {
    storeValue(PUSH_DEVICE_KEY, null);
  }

  /* A tap on a push notification while the board is open. A page that was suspended may not know the
     session yet. */
  function followNotificationTap(event) {
    var message = event.data;
    if (!message || message.type !== NOTIFICATION_TAPPED || !message.sid) return;
    refresh()
      .catch(function () {})
      .then(function () {
        openNotified({ sid: message.sid, view: message.view });
      });
  }

  if ("serviceWorker" in navigator)
    navigator.serviceWorker.addEventListener("message", followNotificationTap);

  window.addEventListener("storage", function (e) {
    var switched = NOTIFY_SWITCHES.some(function (toggle) {
      return e.key === toggle.key;
    });
    if (switched || e.key === null) showNotificationControl();
    HANDLES.forEach(function (handle) {
      if (e.key !== handle.key && e.key !== null) return;
      if (adjusting(handle)) {
        S.adjustment.storedMeanwhile = true;
        return;
      }
      readStoredWidth(handle);
      if (sizeColumns()) rescaleTerminalSoon();
    });
    if (e.key === TERMINAL_KEY || e.key === null) {
      readTerminalClosed();
      requestRender();
    }
  });

  /* Key of a notice -> when a tab entered it, shared by every tab of the origin. */
  function readNotified() {
    var record = Object.create(null);
    try {
      var stored = JSON.parse(storedValue(NOTIFIED_KEY));
      if (stored && typeof stored === "object" && !Array.isArray(stored)) {
        Object.keys(stored).forEach(function (key) {
          record[key] = stored[key];
        });
      }
    } catch (e) {}
    return record;
  }

  /* NotificationRules gives no record where there is nothing to write. */
  function writeNotified(record) {
    if (record) storeValue(NOTIFIED_KEY, JSON.stringify(record));
  }

  /* `startedAt` is when the fetch of the board on screen began. */
  function notifyOfBoard(startedAt) {
    var current = NotificationRules.notices(
      S.sessions.map(function (session) {
        return NotificationRules.input(session, S.itemsBy[session.id]);
      }),
    );
    var step = NotificationRules.poll({
      previous: S.lastNotices,
      current: current,
      record: readNotified(),
      kinds: NotificationRules.kindsOn(notificationSwitches()),
      hidden: document.hidden,
      startedAt: startedAt,
      now: Date.now(),
    });
    S.lastNotices = current;
    writeNotified(step.record);
    if (step.settle.length) {
      setTimeout(function () {
        settleNotices(step.settle);
      }, SETTLE_MS);
    }
  }

  function settleNotices(waiting) {
    var step = NotificationRules.settle({
      waiting: waiting,
      current: S.lastNotices,
      record: readNotified(),
      kinds: NotificationRules.kindsOn(notificationSwitches()),
      hidden: document.hidden,
      now: Date.now(),
    });
    writeNotified(step.record);
    step.raise.map(NotificationRules.shown).forEach(raiseNotification);
  }

  /* Some browsers only allow notifications from a service worker and throw here. */
  function raiseNotification(notice) {
    try {
      var notification = new Notification(notice.title, {
        body: notice.body,
        tag: notice.tag,
        silent: true,
      });
      notification.onclick = function () {
        window.focus();
        openNotified(notice);
        notification.close();
      };
    } catch (e) {}
  }

  /* ---------- boot ---------- */

  document.addEventListener("focusout", drawDeferredSoon);
  ["mousedown", "mouseup", "mousemove", "pointercancel"].forEach(function (type) {
    window.addEventListener(type, followPress, { capture: true, passive: true });
  });
  /* Not captured: that would also bring the blur of every field. */
  window.addEventListener("blur", followPress);

  function showAddressed() {
    followSession(false);
    chooseSession();
    render();
    followStarting(null);
  }

  /* Whether the board on the page has what the address names, if it names anything. */
  function addressKnown() {
    var sid = hashTarget().sid;
    return (
      !sid ||
      startingName(sid) !== null ||
      !!sessionOf(sid) ||
      SessionFollow.target(sid, S.sessions, S.moved) !== null
    );
  }

  /* The system can open a notification's address in a page that was suspended before the session
     began. */
  window.addEventListener("hashchange", function () {
    if (S.phase !== "ready") return;
    if (addressKnown()) {
      showAddressed();
      return;
    }
    refresh()
      .catch(function () {})
      .then(showAddressed);
  });

  setInterval(function () {
    if (!document.hidden)
      keepPlace(function () {
        document.querySelectorAll("[data-ts]").forEach(writeTimeLabel);
      });
    if (S.phase === "ready" && tabStates() !== S.shownTabs) requestRender();
    loadAddresses();
  }, 30000);

  /* Takes the board into the state; drawing it is up to the caller. */
  function applyBoard(board) {
    S.itemsBy = {};
    S.sessions = board.sessions
      .map(function (session) {
        S.itemsBy[session.id] = session.items;
        return session;
      })
      .sort(function (a, b) {
        return str(b.updatedAt).localeCompare(str(a.updatedAt));
      })
      .concat((board.unreadable || []).map(unreadableSession));
    S.starting = (board.starting || []).map(startingSession);
    if (S.startingShown) S.startingShown.session = sessionOf(S.startingShown.session.id);
    S.phase = "ready";
    S.images = board.images || null;
    S.command = str(board.command);
    S.moved =
      board.moved && typeof board.moved === "object" && !Array.isArray(board.moved)
        ? board.moved
        : {};
    followSession(true);
    forgetViewsOfOtherSessions();
    forgetTerminalEnd();
    forgetStartingEnds();
    forgetStartsMade();
    chooseSession();
    S.items = S.itemsBy[S.sid] || [];
    reviewDetails();
  }

  /* A board the server could not read stays in view as a session of its own, which says so. */
  function unreadableSession(broken) {
    S.itemsBy[broken.id] = [];
    return {
      id: broken.id,
      displayedTitle: "Unreadable board",
      live: broken.live,
      unreadable: str(broken.error) || "The server could not read it.",
      items: [],
    };
  }

  /* Reads the board and draws it if it changed. `settle`, if given, is a change of the page's own
     that waits for this board: it is made once the board is read and drawn together with it. */
  function refresh(settle) {
    var startedAt = Date.now();
    var read = ++S.reads;
    var query = PushRules.boardQuery(
      storedValue(PUSH_DEVICE_KEY),
      document.visibilityState === "visible",
    );
    return request("api/board" + query)
      .then(function (response) {
        if (!response.ok) throw new Error("HTTP " + response.status);
        return response.text();
      })
      .then(function (text) {
        /* An answer overtaken by that of a later read is out of date. */
        if (read < S.shownRead) text = S.shownBoard;
        else S.shownRead = read;
        showBoard(text, settle);
        followStarting(null);
        showNeedsYouCount(needsYouCount());
        notifyOfBoard(startedAt);
      });
  }

  function showBoard(text, settle) {
    var changed = text !== S.shownBoard || !!S.held;
    if (!changed && !settle && !S.offline) return;
    keepPlace(function () {
      if (S.offline) {
        S.offline = false;
        setNote("");
      }
      if (changed) {
        S.shownBoard = text;
        applyBoard(JSON.parse(text));
      }
      if (settle) settle();
      if (changed || settle) requestRender();
    });
  }

  /* The footer line naming where the board can be opened from other devices, with the control
     that opens the phone panel, and the warnings about how widely it listens; all stay hidden
     while the server listens on loopback only and the public-address refusal is in force. */
  function loadAddresses() {
    request("api/addresses")
      .then(function (response) {
        if (!response.ok) throw new Error("HTTP " + response.status);
        return response.text();
      })
      .then(function (text) {
        if (text === S.shownAddresses) return;
        var reply = JSON.parse(text);
        var others = (Array.isArray(reply.addresses) ? reply.addresses : []).filter(
          function (entry) {
            return entry.kind !== "loopback";
          },
        );
        S.shownAddresses = text;
        updatePhoneLink(others);
        var reach = $("reach");
        reach.replaceChildren();
        reach.hidden = !others.length;
        if (others.length) {
          reach.append("Reachable at ");
          others.forEach(function (entry, i) {
            if (i) reach.append(" \u00b7 ");
            reach.append(reachableAt(entry, reply));
          });
          if (phoneLinkEntry()) reach.append(" ", phoneButton());
        }
        renderPhonePanel();
        var warnings = [];
        if (reply.wildcardConfigured === true)
          warnings.push(
            "The board listens on every network this machine joins (0.0.0.0 or ::), with no authentication. Listing specific addresses is safer.",
          );
        if (reply.publicAddressesAllowed === true)
          warnings.push(
            "Public addresses are allowed (AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES): the board may be reachable from the internet, with no authentication.",
          );
        var box = $("reach-warnings");
        box.replaceChildren();
        warnings.forEach(function (warning) {
          box.append(noticeBox("warn", warning));
        });
        box.hidden = !warnings.length;
      })
      .catch(function () {});
  }

  function hasQrCode(entry) {
    return typeof entry.qrCode === "string" && entry.qrCode !== "";
  }

  function phoneLinkEntry() {
    return S.phoneEntries.filter(function (entry) {
      return entry.phoneLink === true;
    })[0];
  }

  function phoneEntry(address) {
    return S.phoneEntries.filter(function (entry) {
      return str(entry.address) === address;
    })[0];
  }

  /* Keeps the chosen link across refreshes while it can still go on a phone; the panel closes
     when no link is left to offer. */
  function updatePhoneLink(others) {
    S.phoneEntries = others.filter(hasQrCode);
    S.phoneNameEntry =
      others.filter(function (entry) {
        return typeof entry.nameCheck === "string";
      })[0] || null;
    var link = phoneLinkEntry();
    if (!link) {
      S.phoneOpen = false;
      S.phoneSelected = "";
    } else if (!phoneEntry(S.phoneSelected)) {
      S.phoneSelected = str(link.address);
    }
  }

  function phoneButton() {
    return h("button", {
      type: "button",
      class: "btn quiet open-on-phone",
      "aria-expanded": S.phoneOpen ? "true" : "false",
      "aria-controls": "phone-panel",
      text: "Open on phone",
      onclick: togglePhonePanel,
    });
  }

  function togglePhonePanel() {
    S.phoneOpen = !S.phoneOpen;
    if (S.phoneOpen) S.phoneSelected = str(phoneLinkEntry().address);
    renderPhonePanel();
  }

  function closePhonePanel() {
    S.phoneOpen = false;
    renderPhonePanel();
    var button = $("reach").querySelector(".open-on-phone");
    if (button) button.focus();
  }

  function selectPhoneEntry(address) {
    S.phoneSelected = address;
    renderPhonePanel();
    $("phone-panel").querySelector("[aria-pressed=\"true\"]").focus();
  }

  function renderPhonePanel() {
    var panel = $("phone-panel");
    var entry = S.phoneOpen ? phoneEntry(S.phoneSelected) : null;
    var button = $("reach").querySelector(".open-on-phone");
    if (button) button.setAttribute("aria-expanded", entry ? "true" : "false");
    panel.replaceChildren();
    panel.hidden = !entry;
    if (!entry) return;
    var url = str(entry.url);
    var choices =
      S.phoneEntries.length > 1
        ? h(
            "div",
            { class: "address-choices", role: "group", "aria-label": "Link to open" },
            S.phoneEntries.map(function (other) {
              var address = str(other.address);
              return h("button", {
                type: "button",
                class: "btn quiet",
                "aria-pressed": address === S.phoneSelected ? "true" : "false",
                text: address,
                onclick: function () {
                  selectPhoneEntry(address);
                },
              });
            }),
          )
        : null;
    var link = h(
      "div",
      { class: "row" },
      h("a", { class: "phone-url", href: url, text: url }),
      h("button", {
        type: "button",
        class: "btn quiet",
        text: "Copy",
        onclick: function (e) {
          var copy = e.currentTarget;
          copyText(url).then(function () {
            copy.textContent = "Copied";
            setTimeout(function () {
              copy.textContent = "Copy";
            }, COPIED_MS);
          }, function () {});
        },
      }),
    );
    append(panel, [
      h("img", {
        class: "phone-qr",
        src: serverAddress(entry.qrCode),
        alt: "QR code of " + url,
        width: "200",
        height: "200",
      }),
      h(
        "div",
        { class: "phone-link" },
        h("h2", { text: "Open on phone" }),
        choices,
        link,
        typeof entry.nameCheck === "string"
          ? h("p", {
              class: "hint",
              text: "If this does not open on your phone, use the address instead.",
            })
          : null,
        entry.class === "tailnet"
          ? h("p", {
              class: "hint",
              text: "Tailnet address: reachable wherever that network reaches.",
            })
          : null,
        phoneNameReason(),
        h("button", {
          type: "button",
          class: "btn quiet",
          text: "Close",
          onclick: closePhonePanel,
        }),
      ),
    ]);
  }

  /* ---------- start session ---------- */

  /* The body of a reply that is JSON, or the reason it is not one that can be used. */
  function getJson(path) {
    return request("api/" + path).then(function (response) {
      return response
        .json()
        .catch(function () {
          return {};
        })
        .then(function (body) {
          if (!response.ok) throw new Error(str(body.error) || "HTTP " + response.status);
          return body;
        });
    });
  }

  function stringList(value) {
    return (Array.isArray(value) ? value : []).filter(function (entry) {
      return typeof entry === "string";
    });
  }

  function setStartForm(form) {
    var shown = form === "shown";
    S.start.form = form;
    startButton.setAttribute("aria-expanded", shown ? "true" : "false");
    $("start-panel").hidden = !shown;
  }

  /* Under the bar the form covers what a view or a session is chosen for, so a choice puts it
     aside. The focus is not left in it, where it would hold the on-screen keyboard open. */
  function hideStartForm() {
    if (S.start.form !== "shown" || !barStands()) return;
    if ($("start-panel").contains(document.activeElement)) document.activeElement.blur();
    setStartForm("hidden");
  }

  function revealStartForm() {
    setStartForm("shown");
    placeStartForm();
  }

  /* A form that was put aside comes back as it is; only a closed one is built. */
  function showStartPanel() {
    if (S.start.form === "closed") {
      openStartPanel();
      return;
    }
    revealStartForm();
    var directory = $("start-directory");
    if (directory) focusInStartPanel(directory);
  }

  function toggleStartPanel() {
    if (S.start.form === "shown") closeStartPanel();
    else showStartPanel();
  }

  /* The form is built once per opening, from what the server says right then, and render()
     never touches it, so what the user typed survives the polls. */
  function openStartPanel() {
    var panel = $("start-panel");
    S.start.generation += 1;
    revealStartForm();
    var generation = S.start.generation;
    panel.replaceChildren(startFormPane("div", {}, startHint("Loading…")));
    getJson("start").then(
      function (info) {
        if (generation === S.start.generation) renderStartForm(panel, info);
      },
      function (error) {
        if (generation !== S.start.generation) return;
        var close = startCloseButton();
        panel.replaceChildren(
          startFormPane(
            "div",
            {},
            noticeBox(
              "bad",
              "Could not ask the board server whether a session can be started: " + error.message,
            ),
            h("div", { class: "start-actions" }, close),
          ),
        );
        focusInStartPanel(close);
      },
    );
  }

  /* With a coarse pointer the focus stays where it is: in a text field it would open the
     on-screen keyboard. */
  function focusInStartPanel(el) {
    if (!matchMedia("(pointer: coarse)").matches) el.focus();
  }

  /* A wheel over the form that is open over the page never scrolls the page behind it. */
  function keepWheelInStartPanel(e) {
    if (S.parts.form !== "over" || e.ctrlKey || e.metaKey || !e.deltaY) return;
    var panel = e.currentTarget;
    var boxes = [];
    for (var el = e.target; el; el = el === panel ? null : el.parentElement) {
      if (/^(auto|scroll)$/.test(getComputedStyle(el).overflowY)) boxes.push(el);
    }
    if (!PageLayout.scrollsWithin(boxes, e.deltaY)) e.preventDefault();
  }

  function closeStartPanel() {
    dismissStartPanel();
    (barStands() ? $("sessions-switch") : startButton).focus();
  }

  /* On the sessions page the button leaves that page for the form. */
  function pressStartButton() {
    if (!S.pageOpen) {
      toggleStartPanel();
      return;
    }
    closeSessionsPage();
    if (S.start.form !== "shown") showStartPanel();
  }

  function dismissStartPanel() {
    S.start.generation += 1;
    setStartForm("closed");
    $("start-panel").replaceChildren();
  }

  function startCloseButton() {
    return h("button", {
      type: "button",
      class: "btn quiet",
      text: "Close",
      onclick: closeStartPanel,
    });
  }

  /* The pane of the start panel that holds the form, or what stands in its place. */
  function startFormPane(tag, props) {
    return h(
      tag,
      Object.assign({ class: "pane start-form" }, props),
      h("div", { class: "pane-head" }, h("h2", { text: "Start a session" })),
      h("div", { class: "pane-body" }, [].slice.call(arguments, 2)),
    );
  }

  function renderStartForm(panel, info) {
    var available = info.available === true;
    var reason = str(info.reason);
    var notice = str(info.startNotice);
    var directory = h("input", {
      type: "text",
      id: "start-directory",
      class: "field",
      autocomplete: "off",
      spellcheck: "false",
      placeholder: str(info.home) || null,
    });
    var browser = startBrowser(directory);
    var form = startFormPane(
      "form",
      {
        onchange: showStartMode,
        onsubmit: function (e) {
          e.preventDefault();
          submitStart(startRequest());
        },
      },
      available
        ? notice
          ? noticeBox("warn", notice, { id: "start-notice" })
          : null
        : noticeBox(
            "bad",
            "Sessions cannot be started right now" + (reason ? ": " + reason : ""),
          ),
      h(
        "fieldset",
        { class: "start-fields", id: "start-fields" },
        h(
          "div",
          { class: "start-field" },
          h("label", { class: "start-label", for: "start-directory", text: "Directory" }),
          h("div", { class: "start-directory" }, directory, browser.button),
        ),
        recentDirectoriesField(info, directory),
        startLocationField(),
        startModeField(info),
        h(
          "div",
          { class: "start-field" },
          h("label", { class: "start-label", for: "start-prompt", text: "First prompt" }),
          h("textarea", {
            id: "start-prompt",
            class: "field",
            rows: "4",
            placeholder: "First prompt (optional)",
          }),
        ),
      ),
      h("div", { class: "start-status", id: "start-status", role: "status" }),
      h(
        "div",
        { class: "start-actions" },
        h("button", {
          type: "submit",
          class: "btn primary",
          id: "start-submit",
          disabled: !available,
          text: "Start",
        }),
        startCloseButton(),
      ),
    );
    panel.replaceChildren(form, browser.box);
    focusInStartPanel(directory);
  }

  /* A directory as a row of a list. */
  function directoryButton(label, description, onClick) {
    return h(
      "button",
      {
        type: "button",
        class: "btn path",
        "aria-label": description || null,
        onclick: onClick,
      },
      icon("folder"),
      h("span", { text: label }),
    );
  }

  function recentDirectoriesField(info, input) {
    var recent = stringList(info.recentDirectories);
    if (!recent.length) return null;
    return h(
      "div",
      { class: "start-field" },
      h("span", { class: "start-label", id: "start-recent-label", text: "Recent directories" }),
      h(
        "ul",
        { class: "path-list", "aria-labelledby": "start-recent-label" },
        recent.map(function (directory) {
          return h(
            "li",
            null,
            directoryButton(directory, null, function () {
              input.value = directory;
              input.focus();
            }),
          );
        }),
      ),
    );
  }

  /* The directory browser lists what the server says is in the directory typed in the input,
     and hands the directory it ends on back to the input. */
  function startBrowser(input) {
    var box = h("fieldset", { class: "pane start-browser", id: "start-browser", hidden: true });
    var listing = null; // the last directory that was listed
    var requests = 0;
    var button = h("button", {
      type: "button",
      class: "btn quiet",
      "aria-expanded": "false",
      "aria-controls": "start-browser",
      text: "Browse",
      onclick: function () {
        listing = null;
        list(input.value.trim());
      },
    });

    function setOpen(open) {
      box.hidden = !open;
      button.setAttribute("aria-expanded", open ? "true" : "false");
    }

    function list(path) {
      var request = ++requests;
      setOpen(true);
      if (!listing) box.replaceChildren(startHint("Loading…"));
      getJson("directories" + (path ? "?path=" + encodeURIComponent(path) : "")).then(
        function (reply) {
          if (request !== requests) return;
          var opened = !listing;
          listing = reply;
          draw("");
          /* On a phone the browser stands below the form. */
          if (opened && barStands()) box.scrollIntoView({ block: "nearest" });
        },
        function (error) {
          if (request === requests) draw(error.message);
        },
      );
    }

    function close() {
      requests += 1;
      listing = null;
      box.replaceChildren();
      setOpen(false);
    }

    function entry(label, path, description) {
      return directoryButton(label, description, function () {
        list(path);
      });
    }

    function draw(problem) {
      var here = listing ? str(listing.path) : "";
      var parent = listing ? listing.parent : null;
      var names = listing ? stringList(listing.directories) : [];
      box.replaceChildren();
      append(box, [
        h(
          "div",
          { class: "pane-head" },
          listing ? h("h3", { class: "start-path", text: here }) : null,
          h(
            "div",
            { class: "start-actions" },
            listing
              ? h("button", {
                  type: "button",
                  class: "btn quiet",
                  text: "Use this directory",
                  onclick: function () {
                    input.value = here;
                    close();
                    input.focus();
                  },
                })
              : null,
            h("button", { type: "button", class: "btn quiet", text: "Close browser", onclick: close }),
          ),
        ),
        problem ? noticeBox("bad", problem, { role: "alert" }) : null,
        typeof parent === "string" ? entry("..", parent, "Up to " + parent) : null,
        listing && names.length
          ? h(
              "ul",
              { class: "path-list", "aria-label": "Directories in " + here },
              names.map(function (name) {
                var child = here.replace(/\/$/, "") + "/" + name;
                return h("li", null, entry(name, child));
              }),
            )
          : null,
        listing && !names.length ? startHint("No directories in here.") : null,
      ]);
    }

    return { box: box, button: button };
  }

  /* A choice of one of `values`, as joined segments over their radio buttons. */
  function segments(name, values, chosen) {
    return h(
      "div",
      { class: "segments" },
      values.map(function (value) {
        return h(
          "label",
          { class: "segment" },
          h("input", { type: "radio", name: name, value: value, checked: value === chosen }),
          h("span", { text: value }),
        );
      }),
    );
  }

  /* A row of the form that holds a choice named by `label`. */
  function startChoiceField(name, label, values, chosen, id) {
    var labelId = name + "-label";
    return h(
      "div",
      { class: "start-field", id: id || null, role: "radiogroup", "aria-labelledby": labelId },
      h("span", { class: "start-label", id: labelId, text: label }),
      segments(name, values, chosen),
    );
  }

  function startLocationField() {
    return startChoiceField("start-location", "Session location", ["cage", "host"], "cage");
  }

  function startModeField(info) {
    var modes = stringList(info.cageModes);
    var fallback = str(info.defaultCageMode);
    return startChoiceField(
      "start-mode",
      "Cage mode",
      modes,
      modes.indexOf(fallback) === -1 ? modes[0] : fallback,
      "start-mode-field",
    );
  }

  /* The value chosen in the form's choice `name`, "" where there is none to choose. */
  function chosenValue(name) {
    var input = $("start-panel").querySelector("input[name=\"" + name + "\"]:checked");
    return input ? input.value : "";
  }

  /* The cage mode applies to a cage only. */
  function showStartMode() {
    $("start-mode-field").hidden = chosenValue("start-location") !== "cage";
  }

  function startRequest() {
    var location = chosenValue("start-location");
    var request = { directory: $("start-directory").value.trim(), location: location };
    if (location === "cage") request.mode = chosenValue("start-mode");
    var prompt = $("start-prompt").value;
    if (prompt.trim()) request.prompt = prompt;
    return request;
  }

  /* The fields and the Start button are locked from the submit until the start fails; the Close
     button stays usable. */
  function setStartBusy(busy) {
    $("start-fields").disabled = busy;
    $("start-submit").disabled = busy;
    $("start-browser").disabled = busy;
  }

  function showStartStatus() {
    $("start-status").replaceChildren();
    append($("start-status"), Array.prototype.slice.call(arguments));
  }

  function startHint(text) {
    return h("p", { class: "hint", text: text });
  }

  function startFailure(text, output) {
    showStartStatus(
      noticeBox("bad", text),
      output ? h("pre", { class: "start-output", tabindex: "0", text: output }) : null,
    );
    setStartBusy(false);
    if (S.start.form === "hidden") returnStartForm();
  }

  /* The form comes back by itself over whatever the user went on to, which must not go on taking
     what is typed from under it. */
  function returnStartForm() {
    revealStartForm();
    if (S.parts.form === "over" && $("control").contains(document.activeElement))
      document.activeElement.blur();
  }

  function submitStart(request) {
    var generation = S.start.generation;
    setStartBusy(true);
    showStartStatus(startHint("Opening a window on the desktop…"));
    sendForReply("start", request).then(
      function (reply) {
        if (generation !== S.start.generation) return;
        var body = reply.body || {};
        var name = str(body.name);
        if (reply.ok && name) {
          openStartingSession(name, request.directory, str(body.warning), generation);
        } else {
          startFailure(
            str(body.error) || "The board server could not start the session (HTTP " + reply.status + ")",
            str(body.output),
          );
        }
      },
      function () {
        if (generation === S.start.generation) startFailure("Could not reach the board server");
      },
    );
  }

  /* The session that has just started, on screen before it registers. The board is asked first, as
     the terminal is connected only once the board lists the session. */
  function openStartingSession(name, asked, warning, generation) {
    var id = STARTING + name;
    refresh()
      .catch(function () {})
      .then(function () {
        if (generation !== S.start.generation) return;
        closeStartPanel();
        /* An ended session of the same name may still be on screen; its terminal is not this one's. */
        if (S.sid === id) {
          selectSession(null, "decisions");
          render();
        }
        S.startsMade[id] = { asked: asked, warning: warning };
        openSession(id);
        if (warning) setNote(warning);
        followStarting(null);
      });
  }

  /* What the user should know about a started session once it has registered. */
  function noteStarted(name, asked, directory, warning) {
    var notes = [];
    if (warning) notes.push(warning);
    if (directory && directory !== asked) notes.push(name + " runs in " + directory);
    if (notes.length) setNote(notes.join("; "));
  }

  /* Why the code shows the address although the board has a local name, once the name check
     has run and not passed. */
  function phoneNameReason() {
    var named = S.phoneNameEntry;
    if (!named) return null;
    var name = str(named.address);
    var readme = " See \"Local name and QR code\" in the board's README.";
    var reason;
    if (named.nameCheck === "not answered")
      reason =
        name +
        " did not answer on this network, so the code shows the address." +
        " Is an mDNS responder such as Avahi running on this PC?";
    else if (named.nameCheck === "other addresses")
      reason =
        name +
        " answers on this network with another address than the board's, so the code shows the" +
        " address.";
    else return null;
    return h("p", { class: "hint warn", text: reason + readme });
  }

  function reachableAt(entry, reply) {
    var address = str(entry.address);
    var url = str(entry.url);
    if (
      entry.class === "public" &&
      entry.listening === false &&
      reply.publicAddressesAllowed !== true
    )
      return h("span", { text: address + " (not served, public address)" });
    if (entry.listening === false)
      return h("span", { title: str(entry.problem) || null }, address + " (not listening yet)");
    if (address === "0.0.0.0" || address === "::")
      return address === "::" ? "all IPv6 interfaces" : "all IPv4 interfaces";
    if (url) {
      var anchor = h("a", { href: url, text: url.replace(/^http:\/\//, "").replace(/\/$/, "") });
      if (entry.class !== "tailnet") return anchor;
      return h("span", null, anchor, " (tailnet address, reachable wherever that network reaches)");
    }
    return h("span", { text: address + " (public address, no link)" });
  }

  function poll() {
    if (S.polling) return;
    S.polling = true;
    refresh()
      .catch(function () {
        showNeedsYouCount(0);
        if (S.offline) return;
        S.offline = true;
        setNote(
          "The board server is not running. Start it with: systemctl --user start agent-board.service",
        );
      })
      .then(function () {
        S.polling = false;
        S.detailsFailed = Object.create(null);
        if (!S.offline) askForDetail();
        showNotificationControl();
      });
  }

  buildMessageBox();
  buildKeyRow();
  buildImageControls();
  $("terminal-frame").addEventListener("click", function () {
    if (S.terminal) S.terminal.term.focus();
  });
  $("terminal-frame").addEventListener("focusin", function () {
    S.terminalFocused = true;
    showTerminalKeys();
  });
  $("terminal-frame").addEventListener("focusout", function () {
    S.terminalFocused = false;
    if (S.terminal && S.terminal.pasteKey) S.terminal.pasteKey.cancel();
    showTerminalKeys();
  });
  /* Ahead of xterm.js, which pastes text and stops the event. */
  $("terminal-frame").addEventListener("paste", pasteIntoTerminal, { capture: true });
  $("message-box").addEventListener("paste", pasteIntoMessageBox);
  takeDrops($("terminal-frame"), "terminal");
  takeDrops($("message-box"), "message-box");
  $("terminal-frame").addEventListener("touchstart", startTerminalTouch, { passive: true });
  $("terminal-frame").addEventListener("touchmove", moveTerminalTouch, { passive: false });
  $("terminal-frame").addEventListener("touchend", endTerminalTouch);
  $("terminal-frame").addEventListener("touchcancel", endTerminalTouch);
  /* xterm.js finds the cell under the pointer from the screen's on-screen rectangle, which the
     scaling shrinks, but divides by the unscaled cell size; so pointer events on a scaled
     terminal are replaced, before anything else sees them, with copies at the unscaled point. */
  [
    "mousedown",
    "mouseup",
    "mousemove",
    "click",
    "dblclick",
    "auxclick",
    "contextmenu",
    "wheel",
  ].forEach(function (type) {
    window.addEventListener(type, unscalePointerEvent, { capture: true, passive: false });
  });
  function rescaleTerminalSoon() {
    requestAnimationFrame(function () {
      if (S.compact) sizeMessageBox();
      else placePendingImages();
      if (S.terminal) {
        rescaleTerminal(S.terminal);
        S.terminal.size.roomChanged();
      }
      /* After the frame has its height, which outside the compact view moves the line. */
      fitImageStatus();
      describeHandles();
    });
  }
  window.addEventListener("resize", updateLayout);
  finePointer.addEventListener("change", updateLayout);
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", paintTerminal);
  new MutationObserver(paintTerminal).observe(document.documentElement, {
    attributeFilter: ["data-theme"],
  });
  if (document.fonts) {
    document.fonts.ready.then(updateLayout);
    document.fonts.addEventListener("loadingdone", updateLayout);
  }
  /* What sits above the terminal moves it, and its place in the page changes its room. */
  var aboveTerminal = new ResizeObserver(function () {
    measureBar();
    placeStartForm();
    rescaleTerminalSoon();
  });
  [$("phone-bar"), $("start-bar")].forEach(function (el) {
    aboveTerminal.observe(el);
  });
  /* A frame later, as fitting the list may change the size of what is observed. */
  var listSize = new ResizeObserver(function () {
    requestAnimationFrame(fitSessionList);
  });
  [$("tabs"), $("tab-list")].forEach(function (el) {
    listSize.observe(el);
  });
  $("tabs").addEventListener("scroll", showRowsBelow, { passive: true });
  $("tabs-more").addEventListener("click", scrollListOn);
  $("key-hints-summary").append(icon("fold"));
  $("key-hints-summary").addEventListener("click", function () {
    S.keyHintsChosen = true;
  });
  HANDLES.forEach(listenToHandle);
  startButton.prepend(icon("plus"));
  $("control-menu").append(icon("more"));
  $("sessions-switch").append(icon("fold"));
  $("terminal-close").prepend(icon("terminal-close"));
  $("terminal-close").addEventListener("click", function () {
    closeControlView(true);
    $("terminal-open").focus({ preventScroll: true });
  });
  $("terminal-open").append(icon("terminal-open"));
  $("terminal-open").addEventListener("click", function () {
    closeControlView(false);
    $("terminal-close").focus({ preventScroll: true });
  });
  startButton.addEventListener("click", pressStartButton);
  $("start-panel").addEventListener("wheel", keepWheelInStartPanel, { passive: false });
  window.addEventListener("resize", rescaleTerminalSoon);
  if (window.visualViewport) window.visualViewport.addEventListener("resize", rescaleTerminalSoon);
  if (document.fonts) document.fonts.ready.then(rescaleTerminalSoon);
  /* A row drawn while the symbols font was still loading can keep the fallback glyph. */
  if (document.fonts) {
    document.fonts.addEventListener("loadingdone", function () {
      if (S.terminal) S.terminal.term.refresh(0, S.terminal.term.rows - 1);
    });
  }
  window.addEventListener("online", wakeTerminal);

  HANDLES.forEach(readStoredWidth);
  readTerminalClosed();
  readStoredFolds();
  render();
  updateLayout();
  showNotificationControl();
  openPush();
  poll();
  loadAddresses();
  setInterval(poll, POLL_MS);
  window.addEventListener("focus", function () {
    if (S.terminal) S.terminal.size.focused(true);
  });
  window.addEventListener("blur", function () {
    if (S.terminal) S.terminal.size.focused(false);
  });
  window.addEventListener("pagehide", function () {
    if (S.terminal) S.terminal.size.visible(false);
  });
  ["pointerdown", "keydown"].forEach(function (type) {
    $("control-live").addEventListener(
      type,
      function (e) {
        /* A key the page presses itself says nothing about where the user is. */
        if (S.terminal && e.isTrusted) S.terminal.size.used();
      },
      { capture: true, passive: true },
    );
  });
  document.addEventListener("visibilitychange", function () {
    if (S.terminal) S.terminal.size.visible(!document.hidden);
    wakeTerminal();
    if (document.hidden) return;
    if (S.phase === "ready") requestRender();
    showNotificationControl();
    openPush();
    poll();
  });
})();
