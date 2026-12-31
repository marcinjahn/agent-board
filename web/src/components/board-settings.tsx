/* The board's settings, in groups. A group stands only while it has something to show, and draws
   itself again whenever a store it reads changes. */

import { AppearanceSettings } from "./appearance-settings.tsx";
import { NotificationsControl } from "./notifications-control.tsx";
import { ThisBoard } from "./this-board.tsx";

/* `onShortcuts` is null while no shortcut does anything. */
export function BoardSettings({
  onShortcuts,
  onPair,
}: {
  onShortcuts: (() => void) | null;
  onPair: () => void;
}) {
  return (
    <>
      <AppearanceSettings />
      <NotificationsControl />
      <ThisBoard onShortcuts={onShortcuts} onPair={onPair} />
    </>
  );
}
