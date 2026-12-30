/* What the page says while the host does not answer, and while the board it draws is the kept one. */

import { ago } from "./time-ago.ts";

/* Said above the lists where the page is on the desk, whose user can start the server: the words, and
   the command they end with. */
export const AWAY_WORDS = "The board server is not running. Start it with: ";
export const START_ARGUMENTS = [
  "systemctl",
  "--user",
  "start",
  "agent-board.service",
];
export const START_COMMAND = START_ARGUMENTS.join(" ");
export const AWAY_NOTE = AWAY_WORDS + START_COMMAND;

const RECONNECTING = "Reconnecting…";

export type HostStanding = {
  /** The last read of the board failed. */
  offline: boolean;
  /** When the kept board on the page was read, in ms, or null once the page has one of its own. */
  keptFrom: number | null;
};

/* The age of the kept board, or "" while the page draws none. */
export function keptAge(keptFrom: HostStanding["keptFrom"]): string {
  return keptFrom === null
    ? ""
    : "Last read " + ago(new Date(keptFrom).toISOString());
}

/* The one line of a phone, or "" where there is nothing to say. */
export function awayLine({ offline, keptFrom }: HostStanding): string {
  return [offline ? RECONNECTING : "", keptAge(keptFrom)]
    .filter(Boolean)
    .join(" · ");
}
