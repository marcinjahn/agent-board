/* The addresses the board can be opened at, and the panel that brings one of them to a phone. */

import { signal } from "@preact/signals";

import type { Address, AddressesReply } from "../payloads.ts";

/* One answer of GET api/addresses, with its text to tell whether the next one says the same.
   `others` are the addresses that are not the loopback one. */
export type AddressReading = Omit<AddressesReply, "addresses"> & {
  text: string;
  others: Address[];
};

/* Null before the first answer. */
export const addressReading = signal<AddressReading | null>(null);

export const phoneOpen = signal(false);

export const phoneSelected = signal("");
