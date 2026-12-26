/* Where the board can be opened from other devices, the panel that brings one of those addresses
   to a phone, and the warnings about how widely the board listens. All stay hidden while the
   server listens on loopback only and the public-address refusal is in force. The component draws
   itself again whenever its store changes. */

import { createRef, Fragment } from "preact";
import { useLayoutEffect, useState } from "preact/hooks";

import { phoneEntries, phoneLinkEntry } from "../addresses.ts";
import { COPIED_MS, copyText } from "../clipboard.ts";
import type { Address } from "../payloads.ts";
import { serverAddress } from "../server.ts";
import * as AddressStore from "../stores/addresses.ts";
import type { AddressReading } from "../stores/addresses.ts";
import { NoticeBox } from "./marks.tsx";

const openButton = createRef<HTMLButtonElement>();
const chosenButton = createRef<HTMLButtonElement>();

/* The button that gets the focus once the next draw is on the page, so that a browser that scrolls
   to it does so in the page as it then is. */
let focusAfterDraw: typeof openButton | null = null;

export function closePhonePanel(): void {
  focusAfterDraw = openButton;
  AddressStore.phoneOpen.value = false;
}

/* What is in the three elements is made anew for every reading that says something else, and in
   the panel also for every choice of a link: so the focus, a selected text and "Copied" go. */
export function OpenOnPhone() {
  const reading = AddressStore.addressReading.value;
  const [choices, setChoices] = useState(0);
  const others = reading?.others ?? [];
  const offered = phoneEntries(others);
  const selected = AddressStore.phoneSelected.value;
  const entry = AddressStore.phoneOpen.value
    ? offered.find((other) => other.address === selected)
    : undefined;
  const warnings = reading ? warningsOf(reading) : [];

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
    <>
      <p class="reach" id="reach" hidden={!others.length}>
        {reading && others.length > 0 && (
          <Fragment key={reading.text}>
            <Reachable reading={reading} open={!!entry} />
          </Fragment>
        )}
      </p>
      <div class="phone-panel" id="phone-panel" hidden={!entry}>
        {reading && entry && (
          <Fragment key={choices + " " + reading.text}>
            <PhonePanel entry={entry} offered={offered} others={others} onChoose={choose} />
          </Fragment>
        )}
      </div>
      <div class="reach-warnings" id="reach-warnings" hidden={!warnings.length}>
        {warnings.map((warning) => (
          <NoticeBox key={reading?.text + warning} tone="warn">
            {warning}
          </NoticeBox>
        ))}
      </div>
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

function Reachable({ reading, open }: { reading: AddressReading; open: boolean }) {
  return (
    <>
      {"Reachable at "}
      {reading.others.map((entry, i) => (
        <>
          {i > 0 && " \u00b7 "}
          <ReachableAt entry={entry} publicAllowed={reading.publicAddressesAllowed} />
        </>
      ))}
      {phoneLinkEntry(reading.others) && (
        <>
          {" "}
          <button
            ref={openButton}
            type="button"
            class="btn quiet open-on-phone"
            aria-expanded={open ? "true" : "false"}
            aria-controls="phone-panel"
            onClick={() => togglePhonePanel(reading.others)}
          >
            Open on phone
          </button>
        </>
      )}
    </>
  );
}

function togglePhonePanel(others: Address[]): void {
  const link = phoneLinkEntry(others);
  const open = !AddressStore.phoneOpen.value;
  if (open && link) AddressStore.phoneSelected.value = link.address;
  AddressStore.phoneOpen.value = open;
}

function ReachableAt({ entry, publicAllowed }: { entry: Address; publicAllowed: boolean }) {
  const { address, url } = entry;
  if (entry.class === "public" && entry.listening === false && !publicAllowed)
    return <span>{address + " (not served, public address)"}</span>;
  if (entry.listening === false)
    return <span title={entry.problem || undefined}>{address + " (not listening yet)"}</span>;
  if (address === "0.0.0.0") return <>all IPv4 interfaces</>;
  if (address === "::") return <>all IPv6 interfaces</>;
  if (!url) return <span>{address + " (public address, no link)"}</span>;
  const anchor = <a href={url}>{url.replace(/^http:\/\//, "").replace(/\/$/, "")}</a>;
  if (entry.class !== "tailnet") return anchor;
  return <span>{anchor} (tailnet address, reachable wherever that network reaches)</span>;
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
      <img
        class="phone-qr"
        src={serverAddress(entry.qrCode ?? "")}
        alt={"QR code of " + url}
        width="200"
        height="200"
      />
      <div class="phone-link">
        <h2>Open on phone</h2>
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
          <p class="hint">If this does not open on your phone, use the address instead.</p>
        )}
        {entry.class === "tailnet" && (
          <p class="hint">Tailnet address: reachable wherever that network reaches.</p>
        )}
        <NameReason others={others} />
        <button type="button" class="btn quiet" onClick={closePhonePanel}>
          Close
        </button>
      </div>
    </>
  );
}

function CopyButton({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  function copy(): void {
    copyText(text).then(
      () => {
        setCopied(true);
        setTimeout(() => setCopied(false), COPIED_MS);
      },
      () => {},
    );
  }
  return (
    <button type="button" class="btn quiet" onClick={copy}>
      {copied ? "Copied" : "Copy"}
    </button>
  );
}

/* Why the code shows the address although the board has a local name, once the name check has run
   and not passed. */
function NameReason({ others }: { others: Address[] }) {
  const named = others.find((entry) => typeof entry.nameCheck === "string");
  if (!named) return null;
  const readme = " See \"Local name and QR code\" in the board's README.";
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
