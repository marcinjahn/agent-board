/* The switches of the notifications and what is said about push notifications. The control draws
   itself again whenever its store changes. */

import { Fragment } from "preact";

import { switchNotifications } from "../push.ts";
import * as PushRules from "../rules/push-rules.ts";
import type { Switches } from "../rules/push-rules.ts";
import * as NotificationStore from "../stores/notifications.ts";
import { ListGroup, SwitchRow } from "./grouped-list.tsx";

const SWITCHES: { name: keyof Switches; label: string }[] = [
  { name: "needsYou", label: "Something needs you" },
  { name: "turnEnded", label: "A turn ends" },
  { name: "reports", label: "A report to read" },
];

export function NotificationsControl() {
  const facts = NotificationStore.switchFacts.value;
  if (!facts) return null;
  const pending = NotificationStore.pendingSwitch.value;
  const note = facts.unavailable || pushLine();
  return (
    <div id="notify">
      <ListGroup id="notifications" label="Notifications on this device">
        {!facts.unavailable &&
          SWITCHES.map(({ name, label }) => (
            <SwitchRow
              key={name}
              label={label}
              on={pending?.name === name ? pending.on : facts.on[name]}
              busy={!!pending}
              onSwitch={(on) => switchNotifications(name, on)}
            />
          ))}
      </ListGroup>
      {note !== "" && <Said text={note} />}
    </div>
  );
}

/* The name of a setting may be wider than the column, and breaks after an underscore. */
function Said({ text }: { text: string }) {
  return (
    <p class="grouped-note">
      {text.split(/(?<=_)/).map((part, index) => (
        <Fragment key={index}>
          {index > 0 && <wbr />}
          {part}
        </Fragment>
      ))}
    </p>
  );
}

function pushLine(): string {
  /* A failure is written before the tap's work has ended, and is said when the switches can be
     used again. */
  const failure = NotificationStore.pendingSwitch.value
    ? null
    : NotificationStore.pushFailure.value;
  if (failure === null)
    return PushRules.hostLine(NotificationStore.pushHost.value);
  return failure.cause === "press"
    ? PushRules.pressFailureLine(failure)
    : PushRules.failureLine(failure.reason);
}
