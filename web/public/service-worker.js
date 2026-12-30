/* The board's service worker: it shows the notification a push describes and, on a tap, brings the
   board up on the session it names. The server writes the message
   (`crates/board-server/src/push/notification.rs`). */
"use strict";

var BOARD_NAME = "agent-board";
var TEST_TAG = BOARD_NAME + " test";
var CLICKED = "agent-board-notification";

function filled(value) {
  return typeof value === "string" && value !== "";
}

function messageOf(data) {
  try {
    return data.json();
  } catch (error) {
    return null;
  }
}

/* What to show for a push, also for one that says nothing usable: a browser may withdraw the
   permission of a worker that lets a push pass without a notification. */
function shownFor(message) {
  var notification = message && message.notification;
  if (!notification || !filled(notification.title))
    return {
      title: "Something may need you",
      options: {
        body: "Open the board to see what.",
        tag: BOARD_NAME,
        renotify: true,
        data: { sid: null, view: null, item: null, navigate: null },
      },
    };
  var body = filled(notification.body) ? notification.body : "";
  /* The system can show a push by itself, without this worker. The added words tell the user which
     of the two happened when they try pushes out. */
  if (notification.tag === TEST_TAG) body += " (shown by the app)";
  return {
    title: notification.title,
    options: {
      body: body,
      /* `renotify` is refused without a tag. */
      tag: filled(notification.tag) ? notification.tag : BOARD_NAME,
      renotify: true,
      data: {
        sid: message.sid,
        view: message.view,
        item: filled(message.item) ? message.item : null,
        navigate: notification.navigate,
      },
    },
  };
}

/* The board's own window: other pages of the origin are not it. */
function isBoard(client, scope) {
  var address = new URL(client.url);
  return address.origin === scope.origin && address.pathname === scope.pathname;
}

function addressToOpen(navigate, scope) {
  try {
    if (new URL(navigate).origin === scope.origin) return navigate;
  } catch (error) {
    /* Not a complete address. */
  }
  return scope.href;
}

function openBoard(data) {
  var scope = new URL(self.registration.scope);
  return self.clients
    .matchAll({ type: "window", includeUncontrolled: true })
    .then(function (clients) {
      var boards = clients.filter(function (client) {
        return isBoard(client, scope);
      });
      var board =
        boards.find(function (client) {
          return client.focused;
        }) ||
        boards.find(function (client) {
          return client.visibilityState === "visible";
        }) ||
        boards[0];
      if (!board)
        return self.clients.openWindow(addressToOpen(data.navigate, scope));
      /* The window is told even where the browser does not let it be focused. */
      var focus = board.focus().catch(function () {});
      board.postMessage({
        type: CLICKED,
        sid: data.sid,
        view: data.view,
        item: data.item || null,
      });
      return focus;
    });
}

self.addEventListener("install", function () {
  self.skipWaiting();
});

self.addEventListener("activate", function (event) {
  event.waitUntil(self.clients.claim());
});

self.addEventListener("push", function (event) {
  var shown = shownFor(messageOf(event.data));
  event.waitUntil(
    self.registration.showNotification(shown.title, shown.options),
  );
});

self.addEventListener("notificationclick", function (event) {
  event.notification.close();
  event.waitUntil(openBoard(event.notification.data || {}));
});
