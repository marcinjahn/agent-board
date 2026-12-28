/* How the page looks on this device. A choice applies at once, and the component draws itself again
   whenever its store changes. */

import { chooseCorners, chooseTheme } from "../appearance.ts";
import type { Corners, Theme } from "../rules/appearance.ts";
import * as Appearance from "../stores/appearance.ts";
import { ChoiceRow, ListGroup } from "./grouped-list.tsx";

const THEMES: { value: Theme; words: string }[] = [
  { value: "system", words: "System" },
  { value: "dark", words: "Dark" },
  { value: "light", words: "Light" },
];

const CORNERS: { value: Corners; words: string }[] = [
  { value: "soft", words: "Soft" },
  { value: "square", words: "Square" },
];

export function AppearanceSettings() {
  return (
    <ListGroup id="appearance" label="Appearance on this device">
      <ChoiceRow
        name="theme"
        label="Theme"
        choices={THEMES}
        chosen={Appearance.theme.value}
        onChoose={chooseTheme}
      />
      <ChoiceRow
        name="corners"
        label="Corners"
        choices={CORNERS}
        chosen={Appearance.corners.value}
        onChoose={chooseCorners}
      />
    </ListGroup>
  );
}
