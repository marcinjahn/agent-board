// ==UserScript==
// @name        Send to deploy-hub
// @namespace   session-board
// @description Adds a button to GitHub pull requests that hands the PR to the running deploy hub.
// @version     1.4.0
// @match       https://github.com/*
// @grant       GM_xmlhttpRequest
// @grant       GM_getValue
// @grant       GM_setValue
// @grant       GM_registerMenuCommand
// @connect     127.0.0.1
// @run-at      document-idle
// @downloadURL http://127.0.0.1:7433/deploy-hub.user.js
// @updateURL   http://127.0.0.1:7433/deploy-hub.user.js
// ==/UserScript==

// @namespace keeps the program's earlier name: the userscript manager knows a script by it, so a
// changed one would be installed beside the old copy instead of replacing it.

// Served by the agent-board server, which is where the userscript manager installs and
// updates it from. The manager only takes an update when @version goes up.

(function () {
  "use strict";

  var BOARD = "http://127.0.0.1:7433";
  var PULL_PATH = /^\/([^/]+)\/([^/]+)\/pull\/(\d+)(?:\/|$)/;
  var POLL_MS = 5000;
  var CONTAINER_ID = "deploy-hub-request";
  var TOKEN_KEY = "deviceToken";
  var DEVICE_NAME = "GitHub userscript";
  var PAIRING_LINK = /#pair=([^&\s]+)/;

  // What the button says for each state of the deployment, in full and in the few words that
  // fit beside the merge button, and whether a click sends a request.
  var STATES = {
    none: { label: "Send to deploy-hub", short: "deploy-hub", sends: true },
    requested: { label: "Sent to deploy-hub", short: "Sent to hub" },
    queued: { label: "Queued in deploy-hub", short: "Queued in hub" },
    merging: { label: "deploy-hub: merging", short: "Hub: merging" },
    deploying: { label: "deploy-hub: deploying", short: "Hub: deploying" },
    needs_you: { label: "deploy-hub needs you", short: "Hub needs you" },
    succeeded: { label: "Deployed", short: "Deployed" },
    failed: {
      label: "Deploy failed, send again",
      short: "Failed, resend",
      sends: true,
    },
    cancelled: {
      label: "Send to deploy-hub",
      short: "deploy-hub",
      sends: true,
    },
  };

  // What a request the hub has not acted on yet says instead, by how typing it into the hub
  // went. The reply says nothing about that when nothing was typed.
  var TYPED = {
    sending: { label: "Sending to the hub", short: "Sending to hub" },
    delivered: { label: "The hub has it", short: "Hub has it" },
    unconfirmed: {
      label: "Sent, not confirmed. Send again on the board",
      short: "Unconfirmed",
    },
    failed: { label: "Not sent. Send again on the board", short: "Not sent" },
  };

  // {url, status, error, refusal, sending} of the pull request the button is drawn for. An
  // error lasts until a call succeeds, a refusal of this pull request until it is sent again.
  var shown = null;

  // Set when the board refused the token this browser had, until it is paired again.
  var pairingLost = false;

  function pullUrl() {
    var match = PULL_PATH.exec(location.pathname);
    return match
      ? location.origin + "/" + match[1] + "/" + match[2] + "/pull/" + match[3]
      : null;
  }

  // GitHub's content security policy stops the page itself from calling the board server, and
  // the server refuses cross-site JSON; the userscript manager's own request is bound by neither.
  function request(method, path, body, token) {
    var headers = { "Content-Type": "application/json" };
    if (token) headers.Authorization = "Bearer " + token;
    return new Promise(function (resolve, reject) {
      GM_xmlhttpRequest({
        method: method,
        url: BOARD + path,
        headers: headers,
        data: body ? JSON.stringify(body) : undefined,
        timeout: 10000,
        onload: function (response) {
          var reply = {};
          try {
            reply = JSON.parse(response.responseText);
          } catch (_error) {
            // handled below as a failed call
          }
          if (response.status === 200) resolve(reply);
          else {
            var error = new Error(
              reply.error || "the board server answered " + response.status,
            );
            error.status = response.status;
            reject(error);
          }
        },
        onerror: function () {
          reject(
            new Error(
              "the board server is not running; start it with: systemctl --user start agent-board.service",
            ),
          );
        },
        ontimeout: function () {
          reject(new Error("the board server did not answer"));
        },
      });
    });
  }

  function storedToken() {
    return GM_getValue(TOKEN_KEY, "");
  }

  // The server refuses a token it no longer knows on every route, so such a request is made
  // again without one.
  function call(method, path, body) {
    var token = storedToken();
    return request(method, path, body, token).catch(function (error) {
      if (!token || error.status !== 401) throw error;
      // A token stored meanwhile, by pairing again, is not the one that was refused.
      if (storedToken() === token) GM_setValue(TOKEN_KEY, "");
      pairingLost = true;
      return request(method, path, body);
    });
  }

  function pair() {
    var entered = (
      window.prompt("Pairing code or pairing link from the board:") || ""
    ).trim();
    if (!entered) return;
    var link = PAIRING_LINK.exec(entered);
    request("POST", "/api/pairing-codes/redeem", {
      code: link ? link[1] : entered,
      name: DEVICE_NAME,
    }).then(
      function (device) {
        GM_setValue(TOKEN_KEY, device.token);
        pairingLost = false;
        window.alert("This browser is paired as " + device.name + ".");
        if (shown) {
          redraw();
          refresh();
        }
      },
      function (error) {
        window.alert("Not paired: " + error.message);
      },
    );
  }

  function pullIsOver() {
    var label = document.querySelector(
      '[data-component="StateLabel"][data-status]',
    );
    return !!label && /merged|closed/i.test(label.getAttribute("data-status"));
  }

  function deployState() {
    var item = shown && shown.status && shown.status.item;
    if (!item) return "none";
    if (item.status === "done") return "succeeded";
    if (item.status === "dropped") return "cancelled";
    return STATES[item.deployState] ? item.deployState : "none";
  }

  function wording() {
    var name = deployState();
    return (
      (name === "requested" && TYPED[shown.status.item.typed]) || STATES[name]
    );
  }

  function element(tag, style, text) {
    var node = document.createElement(tag);
    node.style.cssText = style;
    if (text) node.textContent = text;
    return node;
  }

  // A button that cannot send shows a deployment that already has a board item, so it opens the board.
  function draw(container) {
    var name = deployState();
    var state = wording();
    var item = shown.status && shown.status.item;
    var inMergeRow = container.dataset.placement === "mergeRow";
    var button = element(
      "button",
      "font: inherit; font-weight: 600; padding: 5px 16px; border-radius: 6px; cursor: pointer; white-space: nowrap;" +
        "border: 1px solid var(--button-default-borderColor-rest, rgba(128,128,128,.4));" +
        (state.sends
          ? "background: var(--bgColor-accent-emphasis, #0969da); color: var(--fgColor-onEmphasis, #fff);"
          : "background: var(--button-default-bgColor-rest, #f6f8fa); color: var(--fgColor-default, #1f2328);"),
      inMergeRow ? state.short : state.label,
    );
    button.type = "button";
    button.disabled = shown.sending;
    button.addEventListener("click", state.sends ? send : openBoard);
    var mergeButton = inMergeRow && mergeButtonIn(container.parentElement);
    if (mergeButton) {
      var look = getComputedStyle(mergeButton);
      button.style.height = look.height;
      button.style.fontSize = look.fontSize;
    }

    var progress = (name !== "none" && item && item.note) || "";
    var failure =
      shown.error || (shown.refusal && "Not sent: " + shown.refusal + ".");
    var problem = failure;
    if (!problem && pairingLost && !storedToken()) {
      problem = "This browser is no longer paired with the board.";
    }
    if (!problem && shown.status && !shown.status.hubListening && state.sends) {
      problem = "No deploy hub can be reached. Start one with /deploy-hub.";
    }
    // The merge row has room for a few words only, so there the rest goes into the tooltip.
    var note = inMergeRow ? "" : problem || progress;
    var tooltip = inMergeRow ? [state.label, problem || progress] : [];
    if (!state.sends) tooltip.push("Click to open the board.");
    button.title = tooltip.filter(Boolean).join("\n");
    if (inMergeRow && problem) {
      button.style.borderColor = "var(--borderColor-danger-emphasis, #cf222e)";
    }

    container.replaceChildren(button);
    if (note) {
      container.append(
        element(
          "span",
          "color: var(" +
            (failure
              ? "--fgColor-danger, #d1242f"
              : "--fgColor-muted, #59636e") +
            ");",
          note,
        ),
      );
    }
  }

  function openBoard() {
    if (shown && shown.status && shown.status.session) {
      window.open(BOARD + "/#" + shown.status.session, "_blank", "noopener");
    }
  }

  // GitHub's merge button carries no stable attribute, and its label changes with the merge
  // method and the state of the pull request, so it is found by its text.
  function mergeButtonIn(root) {
    if (!root) return null;
    var buttons = root.querySelectorAll("button");
    for (var i = 0; i < buttons.length; i++) {
      if (
        /merge/i.test(buttons[i].textContent) &&
        !buttons[i].closest("#" + CONTAINER_ID)
      )
        return buttons[i];
    }
    return null;
  }

  // The merge button with everything that belongs to it (the arrow that picks the merge method
  // and their wrappers): the outermost element around it that holds no text of its own.
  function mergeControl(mergeBox) {
    var button = mergeButtonIn(mergeBox);
    if (!button) return null;
    var label = button.textContent.trim();
    var control = button;
    while (
      control.parentElement !== mergeBox &&
      control.parentElement.textContent.trim() === label
    ) {
      control = control.parentElement;
    }
    return control;
  }

  var PLACEMENT_STYLE = {
    mergeRow:
      "display: inline-flex; align-items: center; gap: 8px; font-size: 14px; vertical-align: middle;",
    below:
      "display: flex; align-items: center; gap: 12px; margin: 16px 0; font-size: 14px;",
    corner:
      "display: flex; align-items: center; gap: 12px; position: fixed; right: 16px; bottom: 16px;" +
      "z-index: 100; padding: 8px 12px; border-radius: 8px; font-size: 14px;" +
      "background: var(--bgColor-default, #fff); box-shadow: 0 1px 6px rgba(0,0,0,.3);",
  };

  // Right after the merge button when the page shows one, below the merge box when it does not,
  // and pinned to the corner of the window when there is no merge box either, so a change in
  // GitHub's markup moves the button instead of losing it.
  function placement() {
    var mergeBox = document.querySelector('[data-testid="mergebox-partial"]');
    var control = mergeBox && mergeControl(mergeBox);
    if (control)
      return { name: "mergeRow", anchor: control, position: "afterend" };
    if (mergeBox)
      return { name: "below", anchor: mergeBox, position: "afterend" };
    var actions = document.querySelector(".discussion-timeline-actions");
    if (actions)
      return { name: "below", anchor: actions, position: "afterbegin" };
    return { name: "corner", anchor: document.body, position: "beforeend" };
  }

  function isAt(container, target) {
    if (container.dataset.placement !== target.name) return false;
    if (target.position === "afterend")
      return target.anchor.nextElementSibling === container;
    if (target.position === "afterbegin")
      return target.anchor.firstElementChild === container;
    return container.parentElement === target.anchor;
  }

  function place(container) {
    var target = placement();
    if (isAt(container, target)) return;
    container.dataset.placement = target.name;
    container.style.cssText = PLACEMENT_STYLE[target.name];
    target.anchor.insertAdjacentElement(target.position, container);
    if (target.name === "mergeRow") {
      // A row that spaces its children itself needs no margin; one that does not gets the same
      // distance GitHub leaves between its own buttons.
      var rowGap = parseFloat(
        getComputedStyle(container.parentElement).columnGap,
      );
      container.style.marginLeft = rowGap > 0 ? "0" : "8px";
    }
    draw(container);
  }

  function render() {
    var url = pullUrl();
    var container = document.getElementById(CONTAINER_ID);
    if (!url || (pullIsOver() && deployState() === "none")) {
      if (container) container.remove();
      if (!url) shown = null;
      return;
    }
    if (!shown || shown.url !== url) {
      shown = {
        url: url,
        status: null,
        error: "",
        refusal: "",
        sending: false,
      };
      if (container) container.remove();
      container = null;
      refresh();
    }
    if (!container) {
      container = element("div", "");
      container.id = CONTAINER_ID;
    }
    place(container);
  }

  function redraw() {
    var container = document.getElementById(CONTAINER_ID);
    if (container) draw(container);
    else render();
  }

  function settle(request, forUrl) {
    return request
      .then(function (status) {
        if (!shown || shown.url !== forUrl) return;
        shown.status = status;
        shown.error = "";
        if (status.item) shown.refusal = "";
      })
      .catch(function (error) {
        if (!shown || shown.url !== forUrl) return;
        // A 409 is about this pull request, so the next successful poll must not clear it.
        if (error.status === 409) shown.refusal = error.message;
        else shown.error = error.message;
      })
      .then(function () {
        if (!shown || shown.url !== forUrl) return;
        shown.sending = false;
        redraw();
      });
  }

  function refresh() {
    if (!shown || shown.sending || document.hidden) return;
    settle(
      call("GET", "/api/deploy-requests?url=" + encodeURIComponent(shown.url)),
      shown.url,
    );
  }

  function send() {
    if (!shown || shown.sending) return;
    shown.sending = true;
    shown.error = "";
    shown.refusal = "";
    redraw();
    settle(call("POST", "/api/deploy-requests", { url: shown.url }), shown.url);
  }

  // GitHub swaps pages and re-renders the merge box without loading a new document, which
  // drops the button; every change to the page puts it back.
  var pending = false;
  new MutationObserver(function () {
    if (pending) return;
    pending = true;
    requestAnimationFrame(function () {
      pending = false;
      render();
    });
  }).observe(document.body, { childList: true, subtree: true });

  GM_registerMenuCommand("Pair with the board", pair);
  document.addEventListener("visibilitychange", refresh);
  setInterval(refresh, POLL_MS);
  render();
})();
