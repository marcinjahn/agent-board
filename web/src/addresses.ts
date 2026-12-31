/* Reads the board's addresses into their store. */

import { batch } from "@preact/signals";

import type { Address, AddressesReply } from "./payloads.ts";
import { request } from "./server.ts";
import * as AddressStore from "./stores/addresses.ts";
import * as PairingStore from "./stores/pairing.ts";

export function readAddresses(): void {
  request("api/addresses")
    .then((response) => {
      if (!response.ok) throw new Error("HTTP " + response.status);
      return response.text();
    })
    .then(takeReply)
    .catch(() => {});
}

/* The entries that a phone can be given by a code. */
export function phoneEntries(others: Address[]): Address[] {
  return others.filter(
    (entry) => typeof entry.qrCode === "string" && entry.qrCode !== "",
  );
}

export function phoneLinkEntry(others: Address[]): Address | undefined {
  return phoneEntries(others).find((entry) => entry.phoneLink === true);
}

function takeReply(text: string): void {
  if (text === AddressStore.addressReading.peek()?.text) return;
  const reply = JSON.parse(text) as Partial<AddressesReply>;
  const others = (Array.isArray(reply.addresses) ? reply.addresses : []).filter(
    (entry) => entry.kind !== "loopback",
  );
  batch(() => {
    keepChosenLink(others);
    AddressStore.addressReading.value = {
      text,
      others,
      publicAddressesAllowed: reply.publicAddressesAllowed === true,
      wildcardConfigured: reply.wildcardConfigured === true,
    };
  });
}

/* Keeps the chosen link across reads while it can still go on a phone; the panel closes when no
   link is left to offer, unless a paired browser can make a pairing code in it. */
function keepChosenLink(others: Address[]): void {
  const link = phoneLinkEntry(others);
  const chosen = AddressStore.phoneSelected.peek();
  if (!link) {
    if (PairingStore.deviceToken() === null)
      AddressStore.phoneOpen.value = false;
    AddressStore.phoneSelected.value = "";
  } else if (!phoneEntries(others).some((entry) => entry.address === chosen)) {
    AddressStore.phoneSelected.value = link.address;
  }
}
