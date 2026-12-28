/* What the user is to know of the board without opening its settings: how widely it listens, and that
   this device's push subscription could not be renewed. The component draws itself again whenever a
   store it reads changes. */

import * as PushRules from "../rules/push-rules.ts";
import * as AddressStore from "../stores/addresses.ts";
import type { AddressReading } from "../stores/addresses.ts";
import * as NotificationStore from "../stores/notifications.ts";
import { NoticeBox } from "./marks.tsx";

export function BoardWarnings({
  inert,
  onOpenSettings,
}: {
  inert: boolean;
  onOpenSettings: (opener: HTMLElement) => void;
}) {
  const reading = AddressStore.addressReading.value;
  const warnings = reading ? warningsOf(reading) : [];
  const failure = failureAtOpening();
  return (
    <div
      class="board-warnings"
      id="board-warnings"
      inert={inert}
      hidden={!warnings.length && failure === null}
    >
      {warnings.map((warning) => (
        <NoticeBox key={reading?.text + warning} tone="warn">
          {warning}
        </NoticeBox>
      ))}
      {failure !== null && (
        <NoticeBox
          key="push-failure"
          tone="warn"
          button={
            <button
              type="button"
              class="btn quiet"
              onClick={(event) => onOpenSettings(event.currentTarget)}
            >
              Open Settings
            </button>
          }
        >
          {PushRules.failureLine(failure)}
        </NoticeBox>
      )}
    </div>
  );
}

function warningsOf(reading: AddressReading): string[] {
  const warnings = [];
  if (reading.wildcardConfigured)
    warnings.push(
      "The board listens on every network this machine joins (0.0.0.0 or ::), with no authentication. Listing specific addresses is safer.",
    );
  if (reading.publicAddressesAllowed)
    warnings.push(
      "Public addresses are allowed (AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES): the board may be reachable from the internet, with no authentication.",
    );
  return warnings;
}

/* The reason of a failure that no press caused, which the user would not look for in the settings;
   null for none. */
function failureAtOpening(): string | null {
  const failure = NotificationStore.pushFailure.value;
  if (NotificationStore.notifyAsking.value || failure?.cause !== "opening")
    return null;
  return failure.reason;
}
