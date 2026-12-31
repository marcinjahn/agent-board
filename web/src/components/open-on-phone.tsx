/* The button that opens the panel which brings one of the board's addresses to a phone, and that
   panel. Both draw themselves again whenever their store changes. */

import { createRef, Fragment } from "preact";
import { useLayoutEffect, useState } from "preact/hooks";

import { phoneEntries, phoneLinkEntry } from "../addresses.ts";
import type { Address } from "../payloads.ts";
import { getBlob } from "../server.ts";
import * as AddressStore from "../stores/addresses.ts";
import * as PairingStore from "../stores/pairing.ts";
import { BlobImage } from "./blob-image.tsx";
import { useCopy } from "./copy-state.ts";
import { PhonePairing } from "./phone-pairing.tsx";

const openButton = createRef<HTMLButtonElement>();
const chosenButton = createRef<HTMLButtonElement>();

/* The button that gets the focus once the next draw is on the page, so that a browser that scrolls
   to it does so in the page as it then is. */
let focusAfterDraw: typeof openButton | null = null;

export function closePhonePanel(): void {
  focusAfterDraw = openButton;
  AddressStore.phoneOpen.value = false;
}

/* Whether there is something to bring to a phone: a link, or in a paired browser a pairing code. */
export function offersPhone(others: Address[]): boolean {
  return (
    !!phoneLinkEntry(others) || PairingStore.pairing.value.state === "paired"
  );
}

/* The address the open panel shows, undefined while it is closed. */
function shownEntry(others: Address[]): Address | undefined {
  const selected = AddressStore.phoneSelected.value;
  return AddressStore.phoneOpen.value
    ? phoneEntries(others).find((other) => other.address === selected)
    : undefined;
}

function panelShown(others: Address[]): boolean {
  return AddressStore.phoneOpen.value && offersPhone(others);
}

export function OpenOnPhoneButton({ others }: { others: Address[] }) {
  return (
    <button
      ref={openButton}
      type="button"
      class="btn quiet open-on-phone"
      aria-expanded={panelShown(others) ? "true" : "false"}
      aria-controls="phone-panel"
      onClick={() => togglePhonePanel(others)}
    >
      Open on phone
    </button>
  );
}

/* What is in the element is made anew for every reading that says something else and for every
   choice of a link: so the focus, a selected text and "Copied" go. */
export function PhonePanelBox() {
  const reading = AddressStore.addressReading.value;
  const [choices, setChoices] = useState(0);
  const others = reading?.others ?? [];
  const entry = shownEntry(others);

  useLayoutEffect(() => {
    focusAfterDraw?.current?.focus();
    focusAfterDraw = null;
  });

  function choose(address: string): void {
    focusAfterDraw = chosenButton;
    AddressStore.phoneSelected.value = address;
    setChoices(choices + 1);
  }

  return (
    <div class="phone-panel" id="phone-panel" hidden={!panelShown(others)}>
      {reading && entry && (
        <Fragment key={choices + " " + reading.text}>
          <PhonePanel
            entry={entry}
            offered={phoneEntries(others)}
            others={others}
            onChoose={choose}
          />
        </Fragment>
      )}
      {/* Keyed, and outside what a new reading makes anew, so that a code that was made stays. */}
      {panelShown(others) && PairingStore.pairing.value.state === "paired" && (
        <Fragment key="pairing">
          {!entry && <h4>Open on phone</h4>}
          <PhonePairing />
          {!entry && <CloseButton />}
        </Fragment>
      )}
    </div>
  );
}

function togglePhonePanel(others: Address[]): void {
  const link = phoneLinkEntry(others);
  const open = !AddressStore.phoneOpen.value;
  if (open) AddressStore.phoneSelected.value = link?.address ?? "";
  AddressStore.phoneOpen.value = open;
}

function PhonePanel({
  entry,
  offered,
  others,
  onChoose,
}: {
  entry: Address;
  offered: Address[];
  others: Address[];
  onChoose: (address: string) => void;
}) {
  const url = entry.url ?? "";
  return (
    <>
      <BlobImage
        of={entry.qrCode ?? ""}
        read={() => getBlob(entry.qrCode ?? "")}
        class="phone-qr"
        alt={"QR code of " + url}
        width="200"
        height="200"
      />
      <div class="phone-link">
        <h4>Open on phone</h4>
        {offered.length > 1 && (
          <div class="address-choices" role="group" aria-label="Link to open">
            {offered.map(({ address }) => {
              const chosen = address === entry.address;
              return (
                <button
                  ref={chosen ? chosenButton : undefined}
                  type="button"
                  class="btn quiet"
                  aria-pressed={chosen ? "true" : "false"}
                  onClick={() => onChoose(address)}
                >
                  {address}
                </button>
              );
            })}
          </div>
        )}
        <div class="row">
          <a class="phone-url" href={url}>
            {url}
          </a>
          <CopyButton text={url} />
        </div>
        {typeof entry.nameCheck === "string" && (
          <p class="hint">
            If this does not open on your phone, use the address instead.
          </p>
        )}
        {entry.class === "tailnet" && (
          <p class="hint">
            Tailnet address: reachable wherever that network reaches.
          </p>
        )}
        <NameReason others={others} />
        <CloseButton />
      </div>
    </>
  );
}

function CloseButton() {
  return (
    <button type="button" class="btn quiet" onClick={closePhonePanel}>
      Close
    </button>
  );
}

function CopyButton({ text }: { text: string }) {
  const [said, copy] = useCopy(text);
  return (
    <button type="button" class="btn quiet" onClick={copy}>
      {said === "copied" ? "Copied" : "Copy"}
    </button>
  );
}

/* Why the code shows the address although the board has a local name, once the name check has run
   and not passed. */
function NameReason({ others }: { others: Address[] }) {
  const named = others.find((entry) => typeof entry.nameCheck === "string");
  if (!named) return null;
  const readme =
    ' See "Local name and QR code" in the board\'s docs/phone-and-network.md.';
  let reason;
  if (named.nameCheck === "not answered")
    reason =
      named.address +
      " did not answer on this network, so the code shows the address." +
      " Is an mDNS responder such as Avahi running on this PC?";
  else if (named.nameCheck === "other addresses")
    reason =
      named.address +
      " answers on this network with another address than the board's, so the code shows the" +
      " address.";
  else return null;
  return <p class="hint warn">{reason + readme}</p>;
}
