/* The pairing of a browser: what a pairing link carries, what may be typed for a code, and the name
   that is suggested for the device. */

/* A code is in the fragment of its link, which no request carries. */
const LINKED = "#pair=";

/* The code of a pairing link's fragment, or null for any other fragment. */
export function codeInFragment(hash: string): string | null {
  return hash.startsWith(LINKED) ? hash.slice(LINKED.length) : null;
}

/* The code in what was typed or pasted, which may be a whole pairing link. The server reads a code in
   either case and with any separators. */
export function codeTyped(text: string): string {
  const typed = text.trim();
  const linked = typed.indexOf(LINKED);
  return linked < 0 ? typed : typed.slice(linked + LINKED.length);
}

/* The life of a code in words, in whole minutes that are not more than it has. */
export function codeLife(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  if (minutes < 1) return "less than a minute";
  return minutes === 1 ? "1 minute" : minutes + " minutes";
}

export type BrowserFacts = {
  userAgent: string;
  /** Opened from the Home Screen or installed, so in a window of its own. */
  standalone: boolean;
  maxTouchPoints: number;
};

/* The first that fits: browsers name the ones they are built on too. */
const BROWSERS: [RegExp, string][] = [
  [/\bEdg(e|A|iOS)?\//, "Edge"],
  [/\b(OPR|OPiOS)\//, "Opera"],
  [/\bSamsungBrowser\//, "Samsung Internet"],
  [/\b(Firefox|FxiOS)\//, "Firefox"],
  [/\b(Chrome|CriOS)\//, "Chrome"],
  [/\bSafari\//, "Safari"],
];

const SYSTEMS: [RegExp, string][] = [
  [/\biPhone\b/, "iPhone"],
  [/\biPad\b/, "iPad"],
  [/\bAndroid\b/, "Android"],
  [/\bWindows\b/, "Windows"],
  [/\bMacintosh\b/, "Mac"],
  [/\bCrOS\b/, "ChromeOS"],
  [/\bLinux\b/, "Linux"],
];

export function suggestedName({
  userAgent,
  standalone,
  maxTouchPoints,
}: BrowserFacts): string {
  const named = (names: [RegExp, string][]) =>
    names.find(([pattern]) => pattern.test(userAgent))?.[1];
  let system = named(SYSTEMS);
  /* An iPad that asks for desktop pages says that it is a Mac. */
  if (system === "Mac" && maxTouchPoints > 1) system = "iPad";
  if (standalone && (system === "iPhone" || system === "iPad"))
    return system + " Home Screen app";
  const browser = named(BROWSERS) ?? "Browser";
  return system ? browser + " on " + system : browser;
}
