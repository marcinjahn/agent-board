/* The rules of the choice whether a start opens a terminal window. */

/* Whether a start can be made in one of the two ways, and what is said of it. */
export type StartWay = {
  available: boolean;
  /** Why nothing can be started, "" where the server gives no reason. */
  reason: string;
  notice: string;
};

/* Null over a server that cannot start a session without a window. */
export type WindowChoice = {
  openByDefault: boolean;
  withoutWindow: Pick<StartWay, "available" | "reason">;
} | null;

/* `picked` is what the user set the switch to, null while it stands as it opened. */
export function opensWindow(
  choice: WindowChoice,
  picked: boolean | null,
): boolean {
  return !choice || (picked ?? choice.openByDefault);
}

/* The way with a window is the one `offer` itself describes. Its notice says something of the
   window, so it is not said of a start without one. */
export function startWayOf(
  offer: StartWay & { windowChoice: WindowChoice },
  open: boolean,
): StartWay {
  const { windowChoice, available, reason, notice } = offer;
  if (open || !windowChoice) return { available, reason, notice };
  return { ...windowChoice.withoutWindow, notice: "" };
}

/* What a start says of the window: nothing where the server's setting is to decide. */
export function windowAsked(
  choice: WindowChoice,
  open: boolean,
): boolean | undefined {
  return choice && open !== choice.openByDefault ? open : undefined;
}
