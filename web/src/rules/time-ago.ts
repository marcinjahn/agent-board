/* How long ago `iso` was, in words; "" where it is no time. */
export function ago(iso: string): string {
  const time = Date.parse(iso);
  if (isNaN(time)) return "";
  const minutes = Math.max(0, Math.round((Date.now() - time) / 60000));
  if (minutes < 1) return "just now";
  if (minutes < 60) return minutes + " min ago";
  const hours = Math.round(minutes / 60);
  if (hours < 24) return hours + " h ago";
  return Math.round(hours / 24) + " d ago";
}

/* The widest wording of each form `ago()` has, where all figures are equally wide. */
export const WIDEST_AGO = ["just now", "00 min ago", "00 h ago", "000 d ago"];

type Time = string | null | undefined;

/* `time` as a number to compare, or null where there is none or it cannot be parsed. */
export function instant(time: Time): number | null {
  const parsed = Date.parse(time ?? "");
  return isNaN(parsed) ? null : parsed;
}

/* How long it took from `start` to `end`, rounded down to the minute and in two units at most;
   null where that cannot be told. Finer than `ago()`, because it is a measurement. */
export function duration(start: Time, end: Time): string | null {
  const from = instant(start);
  const to = instant(end);
  if (from === null || to === null || to < from) return null;
  const minutes = Math.floor((to - from) / 60000);
  if (minutes < 1) return "under 1 min";
  const hours = Math.floor(minutes / 60);
  if (hours < 1) return minutes + " min";
  if (hours < 24) return inUnits(hours, "h", minutes % 60, "min");
  return inUnits(Math.floor(hours / 24), "d", hours % 24, "h");
}

/* How long a call took, rounded down and in two units at most; "" under a second. */
export function tookFor(ms: number): string {
  const seconds = Math.floor(ms / 1000);
  if (seconds < 1) return "";
  if (seconds < 60) return seconds + " s";
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return inUnits(minutes, "min", seconds % 60, "s");
  return inUnits(Math.floor(minutes / 60), "h", minutes % 60, "min");
}

function inUnits(
  large: number,
  largeUnit: string,
  small: number,
  smallUnit: string,
): string {
  const rest = small ? " " + small + " " + smallUnit : "";
  return large + " " + largeUnit + rest;
}
