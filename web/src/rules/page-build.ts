/* The rules of a page build: which one a document is, whether two are the same, and whether the page
   may reload now to show another one. */

import { isLeftToUser } from "./sent-messages.ts";
import type { SentMessage } from "./sent-messages.ts";

/** The addresses of the script and the stylesheets that a document names. */
export type PageBuild = { script: string; stylesheets: string[] };

/** What the names of all caches of kept pages begin with; `service-worker.js` has the same. */
const PAGE_CACHES = "agent-board-page:";

/** The type of the message that asks the worker to keep the host's page build. */
export const KEEP_PAGE = "agent-board-keep-page";

/** What the names of the caches begin with that hold the kept page of the board below `path`. */
export function keptPagePrefix(path: string): string {
  return PAGE_CACHES + path + ":";
}

/** The page build that a document served at `base` is, or null for any other document. */
export function pageBuildIn(html: string, base: string): PageBuild | null {
  const markup = html
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/(<script\b[^>]*>)[\s\S]*?<\/script\s*>/gi, "$1");
  const scripts: string[] = [];
  const stylesheets: string[] = [];
  const tags = /<(script|link)\b((?:"[^"]*"|'[^']*'|[^'">])*)>/gi;
  for (const [, element = "", rest = ""] of markup.matchAll(tags)) {
    const attributes = attributesOf(rest);
    const valueOf = (name: string) => attributes.get(name) ?? "";
    if (element.toLowerCase() === "script") {
      if (valueOf("type").toLowerCase() === "module")
        scripts.push(valueOf("src"));
    } else if (valueOf("rel").toLowerCase().split(/\s+/).includes("stylesheet"))
      stylesheets.push(valueOf("href"));
  }
  return pageBuildOf(scripts, stylesheets, base);
}

/** The page build of a document that names these scripts and stylesheets, or null: it names exactly
 * one script and at least one stylesheet, all of them the board's own. */
export function pageBuildOf(
  scripts: readonly string[],
  stylesheets: readonly string[],
  base: string,
): PageBuild | null {
  if (scripts.length !== 1 || !stylesheets.length) return null;
  const [script, ...rest] = [...scripts, ...stylesheets].map((name) =>
    ownAddress(name, base),
  );
  const styles = rest.filter((address) => address !== null);
  if (!script || styles.length !== rest.length) return null;
  return { script, stylesheets: styles };
}

function attributesOf(tag: string): Map<string, string> {
  const attributes = new Map<string, string>();
  const pattern =
    /([^\s=>"'/]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?/g;
  for (const [, name = "", double, single, bare] of tag.matchAll(pattern))
    attributes.set(name.toLowerCase(), double ?? single ?? bare ?? "");
  return attributes;
}

/* The whole address of a file of the page, or null for one outside the board's path or of its API. */
function ownAddress(name: string, base: string): string | null {
  if (!name) return null;
  const scope = new URL("./", base);
  let address: URL;
  try {
    address = new URL(name, scope);
  } catch {
    return null;
  }
  const { origin, pathname } = address;
  if (
    origin !== scope.origin ||
    !pathname.startsWith(scope.pathname) ||
    pathname.startsWith(scope.pathname + "api/")
  )
    return null;
  address.hash = "";
  return address.href;
}

/** What tells a page build from every other one. */
export function buildName({ script, stylesheets }: PageBuild): string {
  return [script, ...stylesheets].join(" ");
}

/** What decides whether a page that stays in sight asks again which page build the host serves. */
export type ComparisonStanding = {
  hidden: boolean;
  /** A comparison is under way. */
  unanswered: boolean;
  /** How long ago the last comparison was started. */
  sinceLast: number;
};

/* A host that restarts between two reads of the board is never seen away. */
const COMPARE_AGAIN_MS = 60000;

/** Whether a read of the board now also starts a comparison of the page builds. */
export function comparisonDue(standing: ComparisonStanding): boolean {
  return (
    !standing.hidden &&
    !standing.unanswered &&
    standing.sinceLast >= COMPARE_AGAIN_MS
  );
}

/** Something the user wrote or added that a reload would take away, and what is known of the place it
 * is for. */
export type Unsent =
  | {
      kind: "answer";
      text: string;
      /** Its item is on the board and open. */
      itemOpen: boolean;
      /** The user gave an answer to the item, here or on another device. */
      answered: boolean;
      /** The form to change that answer is open. */
      formOpen: boolean;
    }
  | { kind: "draft"; text: string; takesMessages: boolean }
  | { kind: "message"; state: SentMessage["state"]; takesMessages: boolean }
  | { kind: "images"; controlLive: boolean };

/** Whether the user can still send it, or it is on its way. What has nowhere to go any more would
 * keep the page on an old page build without end. */
export function holdsReload(unsent: Unsent): boolean {
  switch (unsent.kind) {
    case "answer":
      return (
        unsent.text.trim() !== "" &&
        unsent.itemOpen &&
        (!unsent.answered || unsent.formOpen)
      );
    case "draft":
      return unsent.text.trim() !== "" && unsent.takesMessages;
    case "message":
      return (
        unsent.state === "sending" ||
        (isLeftToUser(unsent) && unsent.takesMessages)
      );
    case "images":
      return unsent.controlLive;
  }
}

/** What stands against a reload of the page. */
export type ReloadHolds = {
  hidden: boolean;
  /** There is text in the field with the focus, or something unsent that holdsReload(). */
  textUnsent: boolean;
  startFormOpen: boolean;
  sheetOpen: boolean;
  /** A write to the host has no answer yet. */
  writing: boolean;
  imageSending: boolean;
  /** How long ago the last key went to the terminal that has the focus, or null without one. */
  sinceTerminalKey: number | null;
};

/* Who types in a terminal pauses, and a focus that is only left there ends no wait. */
const TERMINAL_REST_MS = 10000;

/** Whether a reload now takes nothing from the user. */
export function mayReload(holds: ReloadHolds): boolean {
  return !(
    holds.hidden ||
    holds.textUnsent ||
    holds.startFormOpen ||
    holds.sheetOpen ||
    holds.writing ||
    holds.imageSending ||
    (holds.sinceTerminalKey !== null &&
      holds.sinceTerminalKey < TERMINAL_REST_MS)
  );
}
