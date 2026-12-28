/* What the user is to know of the board without opening its settings: how widely it listens, and that
   this device's push subscription could not be renewed. The component draws itself again whenever a
   store it reads changes. */

import { useState } from "preact/hooks";

import { foldedLine } from "../rules/board-warnings.ts";
import * as PushRules from "../rules/push-rules.ts";
import * as AddressStore from "../stores/addresses.ts";
import type { AddressReading } from "../stores/addresses.ts";
import * as NotificationStore from "../stores/notifications.ts";
import { NoticeBox } from "./marks.tsx";

type Said = {
  reading: AddressReading | null;
  warnings: string[];
  /** The line of a push subscription that could not be renewed, or null. */
  failure: string | null;
  onOpenSettings: (opener: HTMLElement) => void;
};

export function BoardWarnings({
  folded = false,
  onOpenSettings,
}: {
  /** The notices wait behind one line, which unfolds them. */
  folded?: boolean;
  onOpenSettings: (opener: HTMLElement) => void;
}) {
  const reading = AddressStore.addressReading.value;
  const failure = failureAtOpening();
  const said: Said = {
    reading,
    warnings: reading ? warningsOf(reading) : [],
    failure: failure === null ? null : PushRules.failureLine(failure),
    onOpenSettings,
  };
  if (folded) return <FoldedWarnings {...said} />;
  return (
    <div
      class="board-warnings"
      id="board-warnings"
      hidden={!said.warnings.length && said.failure === null}
    >
      <Notices {...said} />
    </div>
  );
}

function FoldedWarnings(said: Said) {
  const [open, setOpen] = useState(false);
  const line = foldedLine(
    said.failure === null ? said.warnings : [...said.warnings, said.failure],
  );
  return (
    <div class="board-warnings folded" id="board-warnings" hidden={!line}>
      {line && (
        <button
          type="button"
          class="btn quiet warnings-line"
          aria-expanded={open ? "true" : "false"}
          onClick={() => setOpen(!open)}
        >
          <span class="warnings-first">{line.first}</span>
          {line.more && <span class="warnings-more">{line.more}</span>}
        </button>
      )}
      {line && open && <Notices {...said} />}
    </div>
  );
}

function Notices({ reading, warnings, failure, onOpenSettings }: Said) {
  return (
    <>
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
          {failure}
        </NoticeBox>
      )}
    </>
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
  if (NotificationStore.pendingSwitch.value || failure?.cause !== "opening")
    return null;
  return failure.reason;
}
