/* The rules of the sheet to resume a session. */

import type {
  CageMode,
  SessionControls,
  SessionLocation,
} from "../payloads.ts";
import type { StartChoice } from "../session-pausing.ts";
import type { PressOutcome } from "../stores/session-controls.ts";

/* Why the last start of the session was not made, or "" where nothing is to be said. */
export function startRefusal(outcome: PressOutcome | undefined): string {
  return outcome?.press === "start" && !outcome.ok ? outcome.words : "";
}

/* Whether the sheet stays open. A start that is under way or was refused keeps it, although the
   session may not be resumable for that very reason. */
export function resumeSheetStands({
  session,
  controls,
  underWay,
  refusal,
}: {
  session: { live?: boolean } | undefined;
  controls: SessionControls | undefined;
  underWay: boolean;
  refusal: string;
}): boolean {
  if (!session || session.live) return false;
  return underWay || !!refusal || !!controls?.resumable;
}

/* The line in place of the choice where there is one location, or "" where there is a choice. */
export function onlyLocationWords(
  locations: readonly SessionLocation[],
): string {
  if (locations.length !== 1) return "";
  return locations[0] === "cage"
    ? "Runs in a cage, as it was"
    : "Runs on the host, as it was";
}

export function chosenLocation(
  { location, locations = [] }: SessionControls,
  picked: SessionLocation | null,
): SessionLocation | undefined {
  if (picked) return picked;
  return location && locations.includes(location) ? location : locations[0];
}

/* What is sent; a cage mode means something in a cage only. */
export function startChoiceOf(
  location: SessionLocation | undefined,
  mode: string,
  window?: boolean,
): StartChoice | undefined {
  if (!location) return undefined;
  const choice: StartChoice = { location };
  if (location === "cage" && mode) choice.mode = mode as CageMode;
  if (window !== undefined) choice.window = window;
  return choice;
}

export function whatWillHappen(paused: boolean): string {
  return (
    "Claude Code starts again on this conversation. " +
    (paused ? "Then it is told to carry on." : "Nothing is typed into it.")
  );
}
