/* The addresses the board can be opened at, and the panel that brings one of them to a phone. */

import { signal } from "@preact/signals";

import type { Address } from "../payloads.ts";

export const shownAddresses = signal("");

export const phoneEntries = signal<Address[]>([]);

export const phoneNameEntry = signal<Address | null>(null);

export const phoneOpen = signal(false);

export const phoneSelected = signal("");
