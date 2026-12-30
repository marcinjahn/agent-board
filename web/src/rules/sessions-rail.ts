/* The rule of what the rail of the closed sessions pane lists and says. */

import { SEPARATOR } from "../marks.ts";
import type { SessionRow } from "./session-groups.ts";
import type { SessionTag } from "./session-tag.ts";

/* What the rail takes of a row of the sessions list. */
export type ListedRow = Pick<
  SessionRow,
  "group" | "railMark" | "words" | "paused" | "silenced"
> & {
  id: string;
  title: string;
  current: boolean;
  tag: SessionTag | null;
  /** It waits and calls for the user. */
  calls: boolean;
};

export type RailSession = Pick<
  ListedRow,
  "id" | "title" | "current" | "tag" | "silenced"
> & {
  mark: ListedRow["railMark"];
  /** It has a pause that its mark does not show. */
  paused?: true;
  /** Without a time, which the rail does not keep up to date. */
  state: string;
};

export type SessionsRailSnapshot = {
  waiting: number;
  sessions: RailSession[];
};

/* `rows` are in the order of the list, which the rail keeps. */
export function sessionsRail(rows: readonly ListedRow[]): SessionsRailSnapshot {
  return {
    waiting: rows.filter((row) => row.calls).length,
    sessions: rows
      .filter((row) => row.group !== "ended")
      .map(
        ({
          id,
          title,
          group,
          railMark,
          current,
          tag,
          paused,
          silenced,
          words,
        }) => ({
          id,
          title,
          mark: railMark,
          current,
          tag,
          ...(paused && group === "waiting" && { paused }),
          ...(silenced && { silenced }),
          state: words.join(SEPARATOR),
        }),
      ),
  };
}

export function openSessionsName(waiting: number): string {
  const name = "Open the sessions";
  return waiting > 0 ? name + ", " + waiting + " waiting" : name;
}
