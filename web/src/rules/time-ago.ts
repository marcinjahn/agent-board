/* Keeps the words of one time on one line. */
const NO_BREAK = "\u00a0";

const CLOCK = new Intl.DateTimeFormat("en-GB", {
  hour: "2-digit",
  minute: "2-digit",
});
const DAY = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "short",
});

/* How long ago `iso` was, in words and rounded down; "" where it is no time. */
export function ago(iso: string): string {
  const time = Date.parse(iso);
  return isNaN(time) ? "" : agoAfter(Date.now() - time);
}

/* As ago(), for something that was `ms` milliseconds ago. */
export function agoAfter(ms: number): string {
  const minutes = Math.floor(ms / 60000);
  if (minutes < 1) return "just" + NO_BREAK + "now";
  return inOneUnit(minutes) + NO_BREAK + "ago";
}

/* As agoAfter(), with the unit in full, for words that are only heard. */
export function agoSpoken(ms: number): string {
  const minutes = Math.floor(ms / 60000);
  if (minutes < 1) return "just now";
  const hours = Math.floor(minutes / 60);
  if (hours < 1) return counted(minutes, "minute") + " ago";
  if (hours < 24) return counted(hours, "hour") + " ago";
  return counted(Math.floor(hours / 24), "day") + " ago";
}

function counted(count: number, unit: string): string {
  return count + " " + unit + (count === 1 ? "" : "s");
}

/* How long `ms` milliseconds still are, rounded down to the minute and in two units at most. */
export function timeLeft(ms: number): string {
  const minutes = Math.floor(ms / 60000);
  if (minutes < 1) return unbroken("under 1 min");
  const hours = Math.floor(minutes / 60);
  if (hours < 1) return unbroken(minutes + " min");
  if (hours < 24) return unbroken(inUnits(hours, "h", minutes % 60, "min"));
  return unbroken(inUnits(Math.floor(hours / 24), "d", hours % 24, "h"));
}

/* `words` so that they stay on one line. */
export function unbroken(words: string): string {
  return words.replaceAll(" ", NO_BREAK);
}

/* As `ago()`, with the seconds under a minute: for what is read again within one. */
export function agoInSeconds(iso: string): string {
  const seconds = Math.floor((Date.now() - Date.parse(iso)) / 1000);
  return seconds >= 1 && seconds < 60
    ? seconds + NO_BREAK + "s" + NO_BREAK + "ago"
    : ago(iso);
}

/* For how long something has lasted that began at `iso`, rounded down, so that it never says more
   than has passed; "" under a minute and where `iso` is no time. */
export function lasting(iso: string, now: number): string {
  const time = Date.parse(iso);
  const minutes = Math.floor((now - time) / 60000);
  return minutes >= 1 ? "for" + NO_BREAK + inOneUnit(minutes) : "";
}

/* `minutes` in the largest unit that they fill, rounded down. */
function inOneUnit(minutes: number): string {
  if (minutes < 60) return minutes + NO_BREAK + "min";
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return hours + NO_BREAK + "h";
  return Math.floor(hours / 24) + NO_BREAK + "d";
}

type Time = string | null | undefined;

/* `time` as a number to compare, or null where there is none or it cannot be parsed. */
export function instant(time: Time): number | null {
  const parsed = Date.parse(time ?? "");
  return isNaN(parsed) ? null : parsed;
}

/* The time of day of `at` in the user's zone, and its day where that is not the day of `beside`;
   null where `at` is no time. */
function onTheClock(
  at: string,
  beside: number,
): { clock: string; day: string | null } | null {
  const time = instant(at);
  if (time === null) return null;
  const isSameDay =
    new Date(time).toDateString() === new Date(beside).toDateString();
  return {
    clock: CLOCK.format(time),
    day: isSameDay ? null : DAY.format(time),
  };
}

/* The time of day, after the day where that is another one; "" where `at` is no time. */
export function clockText(at: string, beside: number): string {
  const shown = onTheClock(at, beside);
  if (!shown) return "";
  return shown.day ? shown.day + " " + shown.clock : shown.clock;
}

/* The time of day, or the day alone where that is another one, in words that stay on one line; ""
   where `at` is no time. */
export function clockOrDay(at: string, beside: number): string {
  const shown = onTheClock(at, beside);
  if (!shown) return "";
  return shown.day ? shown.day.replace(" ", NO_BREAK) : shown.clock;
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

/* As `tookFor()`, for a line with little room: "20s", "3m", "1h 5m". */
export function tookShort(ms: number): string {
  const seconds = Math.floor(ms / 1000);
  if (seconds < 1) return "";
  if (seconds < 60) return seconds + "s";
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return minutes + "m";
  const rest = minutes % 60;
  return Math.floor(minutes / 60) + "h" + (rest ? " " + rest + "m" : "");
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
