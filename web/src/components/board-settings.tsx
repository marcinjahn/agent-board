/* The board's settings, in groups. A group stands only while it has something to show. The component
   draws itself again whenever a store it reads changes. */

import * as AddressStore from "../stores/addresses.ts";
import * as NotificationStore from "../stores/notifications.ts";
import { KeyHints } from "./key-hints.tsx";
import type { UsableShortcuts } from "./key-hints.tsx";
import { NotificationsControl } from "./notifications-control.tsx";
import { OpenOnPhone } from "./open-on-phone.tsx";

/* `shortcuts` says which keys work beside those that always do, and is null until the board is
   ready. */
export function BoardSettings({
  shortcuts,
}: {
  shortcuts: UsableShortcuts | null;
}) {
  const switchesKnown = NotificationStore.switchFacts.value !== null;
  const reachable = !!AddressStore.addressReading.value?.others.length;
  return (
    <>
      {switchesKnown && (
        <section class="settings-group">
          <h3>Notifications on this device</h3>
          <NotificationsControl />
        </section>
      )}
      {reachable && (
        <section class="settings-group">
          <h3>This board</h3>
          <OpenOnPhone />
        </section>
      )}
      {shortcuts && (
        <section class="settings-group key-hints">
          <h3>Keyboard shortcuts</h3>
          <KeyHints {...shortcuts} />
        </section>
      )}
    </>
  );
}
