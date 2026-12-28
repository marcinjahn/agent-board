/* The switches of the notifications and what is said about push notifications. The control draws
   itself again whenever its store changes. */

import { Fragment } from "preact";

import { switchNotifications } from "../push.ts";
import * as PushRules from "../rules/push-rules.ts";
import type { Switches } from "../rules/push-rules.ts";
import * as NotificationStore from "../stores/notifications.ts";

type Switch = {
  name: keyof Switches;
  label: string;
  /** What the button of the line switches. */
  subject: string;
};

const SWITCHES: Switch[] = [
  {
    name: "needsYou",
    label: "Browser notifications are ",
    subject: "browser notifications",
  },
  {
    name: "turnEnded",
    label: "When a turn ends: ",
    subject: "notifications when a turn ends",
  },
  {
    name: "reports",
    label: "Reports to read: ",
    subject: "notifications of reports to read",
  },
];

export function NotificationsControl() {
  const facts = NotificationStore.switchFacts.value;
  return (
    <div class="notify" id="notify" hidden={!facts}>
      {facts &&
        (facts.unavailable ? (
          <Said text={facts.unavailable} />
        ) : (
          <SwitchLines on={facts.on} />
        ))}
    </div>
  );
}

function SwitchLines({ on }: { on: Switches }) {
  const line = pushLine();
  return (
    <>
      {SWITCHES.map((toggle) => (
        <SwitchLine key={toggle.name} toggle={toggle} on={on[toggle.name]} />
      ))}
      {line !== "" && <Said text={line} />}
    </>
  );
}

/* The name of a setting may be wider than the column, and breaks after an underscore. */
function Said({ text }: { text: string }) {
  return (
    <p>
      {text.split(/(?<=_)/).map((part, index) => (
        <Fragment key={index}>
          {index > 0 && <wbr />}
          {part}
        </Fragment>
      ))}
    </p>
  );
}

/* While a press is worked on the buttons are not `disabled`, which would take the focus from the one
   pressed. switchNotifications() ignores a press in that time. */
function SwitchLine({ toggle, on }: { toggle: Switch; on: boolean }) {
  const action = on ? "Turn off" : "Turn on";
  return (
    <div>
      <span>{toggle.label + (on ? "on." : "off.")}</span>
      <button
        type="button"
        class="btn small"
        aria-disabled={NotificationStore.notifyAsking.value}
        aria-label={action + " " + toggle.subject}
        onClick={() => switchNotifications(toggle.name, !on)}
      >
        {action}
      </button>
    </div>
  );
}

function pushLine(): string {
  /* A failure is written before the tap's work has ended, and is said when the buttons can be
     used again. */
  const failure = NotificationStore.notifyAsking.value
    ? null
    : NotificationStore.pushFailure.value;
  return failure === null
    ? PushRules.hostLine(NotificationStore.pushHost.value)
    : PushRules.failureLine(failure.reason);
}
