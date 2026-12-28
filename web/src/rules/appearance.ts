/* How the page looks by the user's choice. */

export type Scheme = "dark" | "light";
export type Theme = "system" | Scheme;
export type Corners = "soft" | "square";

export function readTheme(stored: string | null): Theme {
  return stored === "dark" || stored === "light" ? stored : "system";
}

export function readCorners(stored: string | null): Corners {
  return stored === "square" ? "square" : "soft";
}

/* The scheme that data-theme names, or null where the page follows the system. `held` is the one the
   page keeps for the time being in place of the system's. */
export function shownScheme(theme: Theme, held: Scheme | null): Scheme | null {
  return theme === "system" ? held : theme;
}
