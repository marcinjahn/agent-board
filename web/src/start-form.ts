/* The start form's requests: what may be started, what is in a directory, and the start. They write
   the form's store only. */

import { hostReached, NOT_REACHED } from "./host-reached.ts";
import { openStartingSession } from "./open-session.ts";
import type {
  DirectoriesReply,
  Refusal,
  StartReply,
  StartedReply,
} from "./payloads.ts";
import { str } from "./rules/notification-rules.ts";
import type { WindowChoice } from "./rules/start-window.ts";
import { getJson, sendForReply } from "./server.ts";
import * as StartFormStore from "./stores/start-form.ts";
import type {
  DirectoryBrowser,
  Listing,
  StartForm,
  StartOffer,
} from "./stores/start-form.ts";

export type StartRequest = {
  directory: string;
  location: string;
  mode?: string;
  prompt?: string;
  /** Whether a terminal window opens; absent where the server's setting decides. */
  window?: boolean;
};

function stringList(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((entry) => typeof entry === "string")
    : [];
}

/* Whether the form is still the one that was open as `generation`. */
function stillOpen(generation: number): boolean {
  return generation === StartFormStore.start.value.generation;
}

/* ---------- opening and closing ---------- */

/* What the form holds is made once per opening, from what the server says right then. */
export function openForm(): void {
  startOver("shown");
  readOffer();
}

/* Asks what may be started. An answer that the form was opened or closed over is dropped. */
export function readOffer(): void {
  const { generation } = StartFormStore.start.value;
  getJson("start").then(
    (info) => {
      if (stillOpen(generation))
        StartFormStore.offer.value = offerOf(info as Partial<StartReply>);
    },
    (error: Error) => {
      if (stillOpen(generation))
        StartFormStore.offer.value = { problem: error.message };
    },
  );
}

export function closeForm(): void {
  startOver("closed");
}

/* Shows or puts aside a form that is open. */
export function setForm(form: "shown" | "hidden"): void {
  StartFormStore.start.value = { ...StartFormStore.start.value, form };
}

function startOver(form: StartForm["form"]): void {
  const { generation } = StartFormStore.start.value;
  StartFormStore.start.value = { form, generation: generation + 1 };
  StartFormStore.offer.value = null;
  StartFormStore.course.value = null;
  closeBrowser();
}

function offerOf(info: Partial<StartReply>): StartOffer {
  const cageModes = stringList(info.cageModes);
  const usual = str(info.defaultCageMode);
  return {
    available: info.available === true,
    reason: str(info.reason),
    notice: str(info.startNotice),
    windowChoice: windowChoiceOf(info),
    home: str(info.home),
    recentDirectories: stringList(info.recentDirectories),
    locations: stringList(info.locations),
    cageModes,
    cageMode: cageModes.includes(usual) ? usual : cageModes[0],
  };
}

function windowChoiceOf(info: Partial<StartReply>): WindowChoice {
  if (typeof info.openWindow !== "boolean") return null;
  return {
    openByDefault: info.openWindow,
    withoutWindow: {
      available: info.withoutWindow?.available === true,
      reason: str(info.withoutWindow?.reason),
    },
  };
}

/* ---------- the directory browser ---------- */

function changeBrowser(change: Partial<DirectoryBrowser>): void {
  StartFormStore.browser.value = { ...StartFormStore.browser.value, ...change };
}

/* Opens the browser anew on `path`, or on the home directory for "". */
export function browseDirectories(path: string): void {
  changeBrowser({ open: true, listing: null });
  listDirectory(path);
}

/* What was listed before stays until the answer is there. */
export function listDirectory(path: string): void {
  const request = StartFormStore.browser.value.requests + 1;
  changeBrowser({
    requests: request,
    loading: !StartFormStore.browser.value.listing,
  });
  const answered = (change: Partial<DirectoryBrowser>) => {
    const { requests, answers } = StartFormStore.browser.value;
    if (request === requests)
      changeBrowser({ loading: false, answers: answers + 1, ...change });
  };
  getJson(
    "directories" + (path ? "?path=" + encodeURIComponent(path) : ""),
  ).then(
    (reply) =>
      answered({
        listing: listingOf(reply as Partial<DirectoriesReply>),
        problem: "",
      }),
    (error: Error) => answered({ problem: error.message }),
  );
}

export function closeBrowser(): void {
  changeBrowser({
    open: false,
    listing: null,
    loading: false,
    problem: "",
    requests: StartFormStore.browser.value.requests + 1,
  });
}

function listingOf(reply: Partial<DirectoriesReply>): Listing {
  return {
    path: str(reply.path),
    parent: typeof reply.parent === "string" ? reply.parent : null,
    directories: stringList(reply.directories),
  };
}

/* ---------- the start ---------- */

/* Says whether the start failed in the form that asked for it. After a start the form stays locked
   until the session's terminal takes its place. */
export async function submitStart(request: StartRequest): Promise<boolean> {
  if (!hostReached()) {
    StartFormStore.course.value = { failure: NOT_REACHED, output: "" };
    return true;
  }
  const { generation } = StartFormStore.start.value;
  StartFormStore.course.value = "running";
  const reply = await sendForReply("start", request).catch(() => null);
  if (!stillOpen(generation)) return false;
  if (!reply) {
    StartFormStore.course.value = {
      failure: "Could not reach the board server",
      output: "",
    };
    return true;
  }
  const body = (reply.body ?? {}) as Partial<StartedReply & Refusal>;
  const name = str(body.name);
  if (reply.ok && name) {
    openStartingSession({
      name,
      asked: request.directory,
      generation,
    });
    return false;
  }
  StartFormStore.course.value = {
    failure:
      str(body.error) ||
      "The board server could not start the session (HTTP " +
        reply.status +
        ")",
    output: str(body.output),
  };
  return true;
}
