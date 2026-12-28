/* The chosen theme and corners, remembered from one visit to the next. */

import { signal } from "@preact/signals";

import { readCorners, readTheme } from "../rules/appearance.ts";
import type { Corners, Theme } from "../rules/appearance.ts";
import { storedValue, storeValue } from "./remembered.ts";

/* The script of index.html reads these keys too. */
const THEME_KEY = "agent-board.theme";
const CORNERS_KEY = "agent-board.corners";

export const theme = signal<Theme>(readTheme(storedValue(THEME_KEY)));
export const corners = signal<Corners>(readCorners(storedValue(CORNERS_KEY)));

/* Nothing is stored for a default. */
export function rememberTheme(chosen: Theme): void {
  theme.value = chosen;
  storeValue(THEME_KEY, chosen === "system" ? null : chosen);
}

export function rememberCorners(chosen: Corners): void {
  corners.value = chosen;
  storeValue(CORNERS_KEY, chosen === "soft" ? null : chosen);
}
