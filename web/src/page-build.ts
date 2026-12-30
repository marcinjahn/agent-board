/* Brings the page to the host's page build: at every start, return and answer after a silence, and
   about every minute in sight, it asks which one the host serves and, if that is another than the
   running one, has the worker keep it and reloads. `rules/page-build.ts` decides, and
   `service-worker.js` keeps and answers. */

import { topmostModal } from "./modal-stack.ts";
import { handedBack } from "./rules/item-rules.ts";
import { isOpen } from "./rules/notification-rules.ts";
import * as PageBuildRules from "./rules/page-build.ts";
import type { PageBuild, ReloadHolds, Unsent } from "./rules/page-build.ts";
import { itemKey } from "./rules/session-follow.ts";
import { request, writeUnderWay } from "./server.ts";
import { startWorker } from "./service-worker.ts";
import { controlState, itemsShown, sessionOf } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as ImageStore from "./stores/images.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as MessageStore from "./stores/messages.ts";
import * as Remembered from "./stores/remembered.ts";
import * as RowStore from "./stores/rows.ts";
import * as StartFormStore from "./stores/start-form.ts";
import * as TerminalStore from "./stores/terminal.ts";

const DOCUMENT_WAIT_MS = 30000;
const WORKER_WAIT_MS = 10000;

/* The page build to reload for as soon as nothing holds the reload back. */
let waiting: string | null = null;

/* The comparisons are numbered as they start; the answer to an earlier one says nothing once a later
   one has been answered. */
let asked = 0;
let answered = 0;

let underWay = 0;
let lastStartedAt = 0;

let lastTerminalKeyAt: number | null = null;

/* Registers the worker and follows the host's page build from now on. */
export function followPageBuild(): void {
  startWorker();
  for (const type of ["keydown", "input"] as const)
    window.addEventListener(type, noteTerminalKey, {
      capture: true,
      passive: true,
    });
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) pageReturned();
  });
  window.addEventListener("pageshow", ({ persisted }) => {
    if (persisted) pageReturned();
  });
  let away = BoardStore.offline.value;
  BoardStore.offline.subscribe((offline) => {
    if (away && !offline) void compareBuilds();
    away = offline;
  });
  void compareBuilds();
  BoardStore.lastRead.subscribe(boardWasRead);
}

/* Every read of the board is a chance for a reload that was held back. */
function boardWasRead(): void {
  reloadIfDue();
  const due = PageBuildRules.comparisonDue({
    hidden: document.hidden,
    unanswered: underWay > 0,
    sinceLast: Date.now() - lastStartedAt,
  });
  if (due) void compareBuilds();
}

function pageReturned(): void {
  reloadIfDue();
  void compareBuilds();
}

function noteTerminalKey(): void {
  if (TerminalStore.terminalFocused.value) lastTerminalKeyAt = Date.now();
}

/* ---------- the comparison ---------- */

async function compareBuilds(): Promise<void> {
  lastStartedAt = Date.now();
  underWay++;
  try {
    await followHostBuild();
  } finally {
    underWay--;
  }
}

async function followHostBuild(): Promise<void> {
  const order = ++asked;
  const running = runningBuild();
  if (!running) return;
  const host = await hostBuild();
  if (!host || order < answered) return;
  answered = order;
  const build = PageBuildRules.buildName(host);
  if (build === PageBuildRules.buildName(running)) {
    waiting = null;
    /* From here on any other page build is a change of the host's, also one reloaded for before. */
    Remembered.storeWindowValue(Remembered.RELOADED_FOR_KEY, null);
    return;
  }
  if (build === Remembered.windowValue(Remembered.RELOADED_FOR_KEY)) {
    waiting = null;
    return;
  }
  /* Already kept, and every read of the board tries its reload. */
  if (build === waiting) return;
  const kept = await keepOnDevice();
  if (kept === "unanswered" || order !== answered) return;
  waiting = build;
  reloadIfDue();
}

/* Null where the page is not served as a page build, as by the development server. */
function runningBuild(): PageBuild | null {
  const scripts = document.querySelectorAll<HTMLScriptElement>(
    'script[type="module"][src]',
  );
  const stylesheets = document.querySelectorAll<HTMLLinkElement>(
    'link[rel="stylesheet"]',
  );
  return PageBuildRules.pageBuildOf(
    Array.from(scripts, ({ src }) => src),
    Array.from(stylesheets, ({ href }) => href),
    location.href,
  );
}

/* Null where the host does not answer or answers with something else, as a proxy may. */
async function hostBuild(): Promise<PageBuild | null> {
  try {
    const answer = await request("./", {
      cache: "no-cache",
      signal: AbortSignal.timeout(DOCUMENT_WAIT_MS),
    });
    const type = answer.headers.get("Content-Type") ?? "";
    if (!answer.ok || answer.redirected || !/^text\/html\b/i.test(type))
      return null;
    return PageBuildRules.pageBuildIn(await answer.text(), location.href);
  } catch {
    return null;
  }
}

/* What became of the host's page build at the worker. One that acknowledged the message and gives no
   result in time counts as a host that does not answer: it may still be fetching. One that did not
   even acknowledge it counts as no worker: it is an older one, which knows nothing of the kept page
   and would never answer. */
type Kept = "kept" | "refused" | "unanswered" | "no worker";

/* The worker sends the first at once and the second when the keep is over. */
type KeepReply = { acknowledged: true } | { result: Kept };

async function keepOnDevice(): Promise<Kept> {
  if (!("serviceWorker" in navigator)) return "no worker";
  const registration = await navigator.serviceWorker
    .getRegistration()
    .catch(() => undefined);
  const worker = registration?.active;
  if (!worker) return "no worker";
  return new Promise((resolve) => {
    const { port1, port2 } = new MessageChannel();
    let acknowledged = false;
    const settle = (kept: Kept) => {
      clearTimeout(timer);
      port1.close();
      resolve(kept);
    };
    const timer = setTimeout(
      () => settle(acknowledged ? "unanswered" : "no worker"),
      WORKER_WAIT_MS,
    );
    port1.onmessage = ({ data }: MessageEvent<KeepReply>) => {
      if ("result" in data) settle(data.result);
      else acknowledged = true;
    };
    worker.postMessage({ type: PageBuildRules.KEEP_PAGE }, [port2]);
  });
}

/* ---------- the reload ---------- */

function reloadIfDue(): void {
  if (waiting === null || !PageBuildRules.mayReload(reloadHolds())) return;
  Remembered.storeWindowValue(Remembered.RELOADED_FOR_KEY, waiting);
  /* A window that cannot remember it could reload for one page build without end. */
  if (Remembered.windowValue(Remembered.RELOADED_FOR_KEY) !== waiting) return;
  waiting = null;
  location.reload();
}

function reloadHolds(): ReloadHolds {
  return {
    hidden: document.hidden,
    textUnsent: textUnsent(),
    startFormOpen: StartFormStore.start.value.form !== "closed",
    sheetOpen: topmostModal() !== null || LayoutStore.menuOpen.value,
    writing: writeUnderWay(),
    imageSending:
      ImageStore.sending.value || !!ImageStore.intake.value?.isBusy(),
    sinceTerminalKey:
      TerminalStore.terminalFocused.value && lastTerminalKeyAt !== null
        ? Date.now() - lastTerminalKeyAt
        : null,
  };
}

function textUnsent(): boolean {
  return (
    typingInField() ||
    [...unsentAnswers(), ...unsentMessages(), ...unsentImages()].some(
      PageBuildRules.holdsReload,
    )
  );
}

/* The drafts of items that left the board are not among them: their keys lead to no item. */
function unsentAnswers(): Unsent[] {
  return Object.keys(BoardStore.itemsBy.value).flatMap((sid) =>
    itemsShown(sid).map((item) => {
      const key = itemKey(sid, item.id);
      return {
        kind: "answer" as const,
        text: RowStore.drafts.value[key] ?? "",
        itemOpen: isOpen(item),
        answered: handedBack(item),
        formOpen: !!RowStore.editing.value[key],
      };
    }),
  );
}

function unsentMessages(): Unsent[] {
  return MessageStore.sessionsWrittenTo().flatMap((sid) => {
    const takesMessages = canTakeMessages(sid);
    const messages = MessageStore.sent.value[sid] ?? [];
    return [
      {
        kind: "draft" as const,
        text: MessageStore.draftOf(sid).value,
        takesMessages,
      },
      ...messages.map(({ state }) => ({
        kind: "message" as const,
        state,
        takesMessages,
      })),
    ];
  });
}

function unsentImages(): Unsent[] {
  const inBox = ImageStore.pending.value.list().length > 0;
  const left = TerminalStore.imagesLeft.value;
  return [
    ...(inBox ? [TerminalStore.controlSid.value] : []),
    ...(left ? [left.sid] : []),
  ].map((sid) => ({ kind: "images", controlLive: isControlLive(sid) }));
}

/* From the board or through the terminal of its Control view. */
function canTakeMessages(sid: string): boolean {
  return sessionOf(sid)?.takesMessages === true || isControlLive(sid);
}

function isControlLive(sid: string | null): boolean {
  const session = sessionOf(sid);
  return !!session && controlState(session) === "live";
}

/* The terminal takes its keys through a field of its own, whose text is not the user's. */
function typingInField(): boolean {
  const field = document.activeElement;
  if (TerminalStore.terminalFocused.value) return false;
  if (field instanceof HTMLTextAreaElement) return field.value !== "";
  /* A field that takes no text, like a checkbox, has a value but no selection. */
  return (
    field instanceof HTMLInputElement &&
    field.selectionStart !== null &&
    field.value !== ""
  );
}

/* ---------- the kept page ---------- */

/* Deletes the page's files that this device holds: every cache of the board below this path, those of
   its page builds and that of its fonts, icons and manifest. The worker's registration stays, since
   pushes need it, and so do the caches of other boards of the origin. */
export async function deleteKeptPage(): Promise<void> {
  if (!("caches" in window)) return;
  const prefix = PageBuildRules.keptPagePrefix(
    new URL("./", location.href).pathname,
  );
  const names = await caches.keys();
  await Promise.all(
    names
      .filter((name) => name.startsWith(prefix))
      .map((name) => caches.delete(name)),
  );
}
