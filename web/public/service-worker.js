/* The board's service worker. It shows the notification a push describes and, on a tap, brings the
   board up on the session it names; the server writes the message
   (`crates/board-server/src/push/notification.rs`). It also keeps the page on the device, for when
   the host is slow or away. */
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

/* ---------- the kept page ---------- */

/* `rules/page-build.ts` has the same two values for the page. */
const PAGE_CACHES = "agent-board-page:";
const KEEP_PAGE = "agent-board-keep-page";

/* How long an opened page waits for the host before it is given the kept page. */
const HOST_LIMIT_MS = 1000;
const KEEP_LIMIT_MS = 60000;
/* A worker that is not installed shows no push, so the installation does not wait for longer. */
const INSTALL_LIMIT_MS = 10000;

const DOCUMENT_TYPES = ["text/html"];
const SCRIPT_TYPES = ["text/javascript", "application/javascript"];
const STYLESHEET_TYPES = ["text/css"];

/* The page's files whose names stay the same from one page build to the next. */
const FIXED_FILES = [
  "symbols.ttf",
  "symbols-v2.ttf",
  "favicon.svg",
  "favicon.ico",
  "favicon-badge.svg",
  "apple-touch-icon.png",
  "manifest.webmanifest",
];

/* The path keeps boards apart that stand below different paths of one origin. */
function cachePrefix() {
  return PAGE_CACHES + pageScope().pathname + ":";
}

function buildPrefix() {
  return cachePrefix() + "build:";
}

function fixedFilesCache() {
  return cachePrefix() + "files";
}

function pageScope() {
  return new URL(self.registration.scope);
}

/* Whether the address is one of the page's: of the board's path, and nothing of its API. */
function isOfPage(address, scope) {
  return (
    address.origin === scope.origin &&
    address.pathname.startsWith(scope.pathname) &&
    !address.pathname.startsWith(scope.pathname + "api/")
  );
}

function after(milliseconds) {
  return new Promise((resolve) => {
    setTimeout(() => resolve(null), milliseconds);
  });
}

function isPageFile(answer, types) {
  const type = (answer.headers.get("Content-Type") || "").split(";")[0];
  return (
    answer.ok &&
    !answer.redirected &&
    answer.type === "basic" &&
    types.includes(type.trim().toLowerCase())
  );
}

/* The attributes of a tag of the document, by their names in lower case. */
function attributesOf(tag) {
  const attributes = {};
  const pattern =
    /([^\s=>"'/]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?/g;
  for (const [, name, double, single, bare] of tag.matchAll(pattern))
    attributes[name.toLowerCase()] = double ?? single ?? bare ?? "";
  return attributes;
}

/* The addresses of the script and the stylesheets the document names, or null where it is no page
   build. A worker has no parser for HTML. */
function filesNamedIn(html) {
  const scope = pageScope();
  const markup = html
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/(<script\b[^>]*>)[\s\S]*?<\/script\s*>/gi, "$1");
  const scripts = [];
  const stylesheets = [];
  const tags = /<(script|link)\b((?:"[^"]*"|'[^']*'|[^'">])*)>/gi;
  for (const [, element, rest] of markup.matchAll(tags)) {
    const { type, src, rel, href } = attributesOf(rest);
    if (element.toLowerCase() === "script") {
      if ((type || "").toLowerCase() === "module") scripts.push(src);
    } else if ((rel || "").toLowerCase().split(/\s+/).includes("stylesheet"))
      stylesheets.push(href);
  }
  if (scripts.length !== 1 || !stylesheets.length) return null;
  const files = [];
  for (const name of [...scripts, ...stylesheets]) {
    if (!name) return null;
    const address = new URL(name, scope.href);
    if (!isOfPage(address, scope)) return null;
    address.hash = "";
    files.push(address.href);
  }
  return { script: files[0], stylesheets: files.slice(1) };
}

function addressesOf(files) {
  return [files.script, ...files.stylesheets];
}

/* The page build the host's answer is, or null. */
async function buildIn(answer) {
  if (!isPageFile(answer, DOCUMENT_TYPES)) return null;
  const document = answer.clone();
  const files = filesNamedIn(await answer.text());
  if (!files) return null;
  const tag = answer.headers.get("ETag");
  const id = tag ? tag.replace(/^W\//, "") : addressesOf(files).join(" ");
  return { id, document, files };
}

/* ---------- keeping a page build ---------- */

/* A page build is written by one keep at a time. */
let keeping = Promise.resolve();
/* The requests for the document are numbered as they start, so that a late answer of the host does
   not put an older page build in the place of a newer one. */
let documentsAsked = 0;
let settled = { asked: 0, result: "unanswered" };

/* Keeps the page build that `answer` is. Resolves to "kept", to "refused" where the device does not
   store it, or to "unanswered" where the host did not give all of one. */
async function keep(answer, asked) {
  const build = await buildIn(answer).catch(() => null);
  if (!build) return "unanswered";
  const turn = keeping.then(() => keepInTurn(build, asked));
  keeping = turn.catch(() => {});
  return turn;
}

async function keepInTurn(build, asked) {
  if (asked < settled.asked) return settled.result;
  const result = await keepBuild(build);
  if (result !== "unanswered") settled = { asked, result };
  return result;
}

async function keepBuild({ id, document, files }) {
  const name = buildPrefix() + id;
  try {
    if (await pageIn(name)) {
      await deleteBuildsBut(name);
      return "kept";
    }
    /* What an interrupted keep left. */
    await caches.delete(name);
  } catch (error) {
    return refused();
  }
  /* All of them before the first is stored: from here on only the device can fail. */
  const answers = await fetchFiles(files).catch(() => null);
  if (!answers) return "unanswered";
  try {
    const cache = await caches.open(name);
    for (const [address, answer] of answers) await cache.put(address, answer);
    /* Last, because a cache counts from its document on. */
    await cache.put(pageScope().href, document);
    await deleteBuildsBut(name);
    return "kept";
  } catch (error) {
    return refused();
  }
}

/* Without a kept page the next opening waits for the host. An older one would be shown again and
   again, as this device takes no newer one. */
async function refused() {
  await deleteBuildsBut(null).catch(() => {});
  return "refused";
}

function fetchFiles({ script, stylesheets }) {
  return Promise.all([
    fetchFile(script, SCRIPT_TYPES),
    ...stylesheets.map((address) => fetchFile(address, STYLESHEET_TYPES)),
  ]);
}

/* The answer is read to its end, so that a connection that breaks is not taken for a device that
   does not store. */
async function fetchFile(address, types) {
  const answer = await fetch(address, {
    signal: AbortSignal.timeout(KEEP_LIMIT_MS),
  });
  if (!isPageFile(answer, types)) throw new Error("not a file of the page");
  const whole = answer.clone();
  await answer.arrayBuffer();
  return [address, whole];
}

async function keepHostPage() {
  const asked = ++documentsAsked;
  try {
    const answer = await fetch(pageScope().href, {
      cache: "no-cache",
      signal: AbortSignal.timeout(KEEP_LIMIT_MS),
    });
    return await keep(answer, asked);
  } catch (error) {
    return "unanswered";
  }
}

/* The caches of this board's page builds, the newest first. */
async function buildCaches() {
  const names = await caches.keys();
  return names.filter((name) => name.startsWith(buildPrefix())).reverse();
}

async function deleteBuildsBut(kept) {
  const names = (await buildCaches()).filter((name) => name !== kept);
  await Promise.all(names.map((name) => caches.delete(name)));
}

/* The document and the files of the page build in this cache, or null where it holds no whole one. */
async function pageIn(name) {
  const document = await fileIn(name, pageScope().href);
  const named = document && filesNamedIn(await document.clone().text());
  if (!named) return null;
  const files = new Map();
  for (const address of addressesOf(named)) {
    const file = await fileIn(name, address);
    if (!file) return null;
    files.set(address, file);
  }
  return { document, files };
}

/* By the cache's name, because opening a cache that is gone would make it anew. */
async function fileIn(name, address) {
  return caches.match(address, { cacheName: name, ignoreVary: true });
}

/* ---------- answering from the kept page ---------- */

/* The files of the kept page given last, by address. A newer page build may take its place before
   the page has asked for them, and the host no longer has them then. */
let given = new Map();

async function keptPage() {
  try {
    for (const name of await buildCaches()) {
      const page = await pageIn(name);
      if (page) return page;
    }
  } catch (error) {
    /* A device whose storage cannot be read holds no page. */
  }
  return null;
}

function answerPage(event) {
  const asked = ++documentsAsked;
  const host = fetch(event.request, { cache: "no-cache" });
  /* Copied before the page reads it, since a body is read once. It is kept also when it comes after
     the limit. */
  const copy = host.then((answer) => answer.clone());
  event.waitUntil(copy.then((answer) => keep(answer, asked)).catch(() => {}));
  event.respondWith(pageAnswer(host));
}

async function pageAnswer(host) {
  /* A proxy in front of a host that is away answers with a status from 500 on. */
  const usable = host.then(
    (answer) => (answer.status >= 500 ? null : answer),
    () => null,
  );
  const answer = await Promise.race([usable, after(HOST_LIMIT_MS)]);
  if (answer) return answer;
  const page = await keptPage();
  if (!page) return host;
  given = page.files;
  return page.document;
}

async function buildFileAnswer(request) {
  const file = await keptFile(request.url);
  return file || fetch(request);
}

async function keptFile(address) {
  const page = await keptPage();
  const file = page?.files.get(address) ?? given.get(address);
  return file?.clone();
}

/* ---------- the files with fixed names ---------- */

function answerFixedFile(event) {
  const { request } = event;
  const host = fetch(request, { cache: "no-cache" });
  const copy = host.then((answer) => answer.clone());
  event.waitUntil(
    copy.then((answer) => keepFixedFile(request.url, answer)).catch(() => {}),
  );
  event.respondWith(
    fileIn(fixedFilesCache(), request.url)
      .catch(() => null)
      .then((file) => file || host),
  );
}

async function keepFixedFile(address, answer) {
  if (!answer.ok || answer.redirected || answer.type !== "basic") return;
  const tag = answer.headers.get("ETag");
  const kept = await fileIn(fixedFilesCache(), address);
  if (tag && kept?.headers.get("ETag") === tag) return;
  const cache = await caches.open(fixedFilesCache());
  await cache.put(address, answer);
}

function isFixedFile(address, scope) {
  return (
    address.search === "" &&
    FIXED_FILES.includes(address.pathname.slice(scope.pathname.length))
  );
}

/* ---------- the worker's events ---------- */

/* Which requests are answered is decided before anything stored is read, as the browser wants it:
   a script or a stylesheet that the kept page does not name comes from the network. */
self.addEventListener("fetch", function (event) {
  const { request } = event;
  const scope = pageScope();
  const address = new URL(request.url);
  if (request.method !== "GET" || !isOfPage(address, scope)) return;
  if (request.mode === "navigate") {
    if (address.pathname === scope.pathname) answerPage(event);
  } else if (isFixedFile(address, scope)) answerFixedFile(event);
  else if (request.destination === "script" || request.destination === "style")
    event.respondWith(buildFileAnswer(request));
});

self.addEventListener("message", function (event) {
  const port = event.ports[0];
  if (!port || !event.data || event.data.type !== KEEP_PAGE) return;
  /* Tells the page that this worker knows the message, however long the keep takes. */
  port.postMessage({ acknowledged: true });
  event.waitUntil(
    keepHostPage().then((result) => port.postMessage({ result })),
  );
});

self.addEventListener("install", function (event) {
  self.skipWaiting();
  event.waitUntil(Promise.race([keepHostPage(), after(INSTALL_LIMIT_MS)]));
});

self.addEventListener("activate", function (event) {
  event.waitUntil(
    Promise.all([self.clients.claim(), deleteUnknownCaches().catch(() => {})]),
  );
});

/* Those of this board that an earlier version of the worker made. */
async function deleteUnknownCaches() {
  const names = await caches.keys();
  const unknown = names.filter(
    (name) =>
      name.startsWith(cachePrefix()) &&
      !name.startsWith(buildPrefix()) &&
      name !== fixedFilesCache(),
  );
  await Promise.all(unknown.map((name) => caches.delete(name)));
}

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
