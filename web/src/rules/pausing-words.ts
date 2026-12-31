/* What the page says of pausing, resuming and silencing a session. */

import type {
  PauseAllReply,
  PausedSession,
  SessionControls,
} from "../payloads.ts";
import type { PauseTarget } from "./pause-target.ts";
import { tagName, taggedWords } from "./session-tag.ts";

const DID_NOT_WORK = "That did not work. Try again.";
const CANNOT_BE_RESUMED = "It cannot be resumed from the board.";
const CANNOT_BE_PAUSED = "Cannot be paused from the board";

const NOT_SAVED = "That change was not saved. Try again.";

/* How many titles a sentence of the report names. */
const MOST_TITLES = 3;

/* What a refused request answered; the status is 0 where there was no answer. */
export type RefusedPress = { status: number; kind?: string; error?: string };

/* Why a session is not resumable. The start of one can be refused for another location as well. */
function notResumable(kind: string | undefined, directory?: string): string {
  switch (kind) {
    case "no_record":
      return "The board has no record of where this session ran. In its directory, run Claude Code with --resume and the id below.";
    case "directory_gone":
      return directory
        ? "Its directory is gone: " + directory
        : "Its directory is gone.";
    case "no_conversation":
      return "Its conversation is no longer on this PC.";
    case "running":
      return "Its Claude Code still runs, but the board has lost touch with it. End it in its terminal, then resume it here.";
    case "resuming":
      return "";
    case "other_location":
      return "Its conversation can be opened only where it ran.";
    default:
      return CANNOT_BE_RESUMED;
  }
}

/* Why the session cannot be resumed, or "" where it can be or nothing is to be said. */
export function whyNotResumable(controls: SessionControls): string {
  const { resumable, whyNotResumable: kind, directory } = controls;
  return resumable !== false ? "" : notResumable(kind, directory);
}

/* Why the session cannot be paused, or "" where it can be or nothing is to be said. */
export function whyNotPausable({ pausable, why }: SessionControls): string {
  if (pausable || why === "not_live") return "";
  if (why === "not_launched")
    return CANNOT_BE_PAUSED + ": not started with the launcher";
  if (why === "takes_no_messages")
    return CANNOT_BE_PAUSED + ": its terminal takes no messages";
  return CANNOT_BE_PAUSED + ".";
}

/* What to say of a refused pause or resume, or "" where the board shows it. */
export function pressRefused({ status, kind }: RefusedPress): string {
  if (kind === "cannot_be_paused") return CANNOT_BE_PAUSED + ".";
  if (kind === "not_paused") return "";
  if (kind === "not_running")
    return "It is not running any more. Press Resume again to start it.";
  if (status === 503)
    return "The session did not answer, so nothing was sent. Try again.";
  return DID_NOT_WORK;
}

/* What to say of a refused resumed start, or "" where the board shows it. */
export function resumedStartRefused(
  { status, kind, error }: RefusedPress,
  directory?: string,
): string {
  if (status === 409) return notResumable(kind, directory);
  if (status === 503 && error) return couldNotBeResumed(error);
  return DID_NOT_WORK;
}

const COULD_NOT_BE_RESUMED = "Could not be resumed: ";

function couldNotBeResumed(reason: string): string {
  return reason.startsWith(COULD_NOT_BE_RESUMED)
    ? reason
    : COULD_NOT_BE_RESUMED + reason;
}

export function silenceNotSaved(): string {
  return NOT_SAVED;
}

export const CHOOSE_PAUSE_TARGET = "Choose what to pause";

export function pauseTargetName(target: PauseTarget): string {
  return target === null ? "All sessions" : tagName(target);
}

/* The words of the button without its number: the verb, and what it pauses, which is all that a
   narrow button says of them. */
export const PAUSE_VERB = "Pause";

export function pauseAllObject(target: PauseTarget): string {
  return target === null ? "all" : tagName(target);
}

export function pauseAllWords(target: PauseTarget): string {
  return `${PAUSE_VERB} ${pauseAllObject(target)}`;
}

/* Without a number while it is not known. */
export function pauseAllName(
  atWork: number | null,
  target: PauseTarget,
): string {
  const words = pauseAllWords(target);
  return atWork === null ? words : `${words} (${atWork})`;
}

export function noneAtWork(target: PauseTarget): string {
  return target === null
    ? "No session is working"
    : `No session ${taggedWords(target)} is working`;
}

export function pauseAllQuestion(atWork: number, target: PauseTarget): string {
  const tagged = target === null ? "" : " " + taggedWords(target);
  return atWork === 1
    ? `Pause 1 working session${tagged}?`
    : `Pause ${atWork} working sessions${tagged}?`;
}

export function pauseAllRefused(): string {
  return DID_NOT_WORK;
}

/* "2 background tasks still run" */
export function backgroundWords(running: number): string {
  return running === 1
    ? "1 background task still runs"
    : running + " background tasks still run";
}

function titlesOf(sessions: readonly PausedSession[]): string {
  const named = sessions
    .slice(0, MOST_TITLES)
    .map(({ title }) => title || "Untitled session")
    .join(", ");
  const more = sessions.length - MOST_TITLES;
  return more > 0 ? `${named} and ${more} more` : named;
}

/* A sentence of what became of `sessions`, with `one` or `many` after their number. */
function named(
  sessions: readonly PausedSession[],
  one: string,
  many: string,
): string[] {
  if (sessions.length === 0) return [];
  const words = sessions.length === 1 ? one : many;
  return [`${sessions.length} ${words}: ${titlesOf(sessions)}.`];
}

function counted(number: number, one: string, many: string): string[] {
  return number > 0 ? [`${number} ${number === 1 ? one : many}.`] : [];
}

/* The report of Pause all, a sentence each, for the target that was pressed. */
export function pauseAllReport(
  reply: PauseAllReply,
  target: PauseTarget,
): string[] {
  const { asked, held, notReached, leftAlone } = reply;
  if (!asked.length && !held.length && !notReached.length)
    return [noneAtWork(target) + "."];
  const heading = target === null ? [] : [`Sessions ${taggedWords(target)}:`];
  const ofKind = (kind: string) =>
    notReached.filter((session) => session.kind === kind);
  const ofOtherKinds = notReached.filter(
    ({ kind }) => kind !== "not_answering" && kind !== "not_saved",
  );
  return [
    ...heading,
    ...counted(asked.length, "asked to pause", "asked to pause"),
    ...named(held, "waits for a question", "wait for a question"),
    ...named(ofKind("not_answering"), "did not answer", "did not answer"),
    ...named(
      ofKind("not_saved"),
      "could not be saved, so it was not asked",
      "could not be saved, so they were not asked",
    ),
    ...named(ofOtherKinds, "could not be reached", "could not be reached"),
    ...counted(
      leftAlone.cannotBePaused,
      "cannot be paused from the board",
      "cannot be paused from the board",
    ),
    ...counted(
      leftAlone.idle,
      "idle session was left alone",
      "idle sessions were left alone",
    ),
  ];
}
