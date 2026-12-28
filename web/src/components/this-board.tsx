/* What belongs to this board: where it can be opened from other devices, with the panel that brings
   one of those addresses to a phone, and the way to the keyboard shortcuts. The component draws
   itself again whenever a store it reads changes. */

import { phoneLinkEntry } from "../addresses.ts";
import type { Address } from "../payloads.ts";
import * as AddressStore from "../stores/addresses.ts";
import * as LayoutStore from "../stores/layout.ts";
import { ListGroup, ListRow, PlainRow } from "./grouped-list.tsx";
import { OpenOnPhoneButton, PhonePanelBox } from "./open-on-phone.tsx";

/* `onShortcuts` is null while no shortcut does anything. */
export function ThisBoard({
  onShortcuts,
}: {
  onShortcuts: (() => void) | null;
}) {
  const reading = AddressStore.addressReading.value;
  const others = reading?.others ?? [];
  const shortcuts = LayoutStore.fine.value ? onShortcuts : null;
  if (!others.length && !shortcuts) return null;
  return (
    <>
      <ListGroup
        id="reach"
        label="This board"
        end={
          phoneLinkEntry(others) && (
            <OpenOnPhoneButton key={reading?.text} others={others} />
          )
        }
      >
        {/* A row is made anew for every reading that says something else, so that the focus and a
            selected text go. */}
        {others.map((entry) => (
          <AddressRow
            key={reading?.text + entry.address}
            entry={entry}
            publicAllowed={!!reading?.publicAddressesAllowed}
          />
        ))}
        {shortcuts && (
          <ListRow
            key="shortcuts"
            class="plain"
            title="Keyboard shortcuts"
            chevron
            onClick={shortcuts}
          />
        )}
      </ListGroup>
      <PhonePanelBox />
    </>
  );
}

function AddressRow({
  entry,
  publicAllowed,
}: {
  entry: Address;
  publicAllowed: boolean;
}) {
  const { address, url } = entry;
  if (entry.class === "public" && entry.listening === false && !publicAllowed)
    return <PlainRow name={address} line="not served, public address" />;
  if (entry.listening === false)
    return (
      <PlainRow
        name={address}
        tip={entry.problem || undefined}
        line="not listening yet"
      />
    );
  if (address === "0.0.0.0") return <PlainRow name="all IPv4 interfaces" />;
  if (address === "::") return <PlainRow name="all IPv6 interfaces" />;
  if (!url) return <PlainRow name={address} line="public address, no link" />;
  return (
    <PlainRow
      name={
        <a href={url}>{url.replace(/^http:\/\//, "").replace(/\/$/, "")}</a>
      }
      line={
        entry.class === "tailnet" &&
        "tailnet address, reachable wherever that network reaches"
      }
    />
  );
}
