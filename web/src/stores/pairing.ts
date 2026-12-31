/* Whether this browser is paired with the board: the device token it holds and the name it is
   paired as. The token is never shown or logged. */

import { signal } from "@preact/signals";

import { DEVICE_KEY, storedValue, storeValue } from "./remembered.ts";

export type Device = { token: string; name: string };

export type Pairing =
  | ({ state: "paired" } & Device)
  | { state: "notPaired" }
  /* The board refused the token that this page held. */
  | { state: "noLongerPaired" };

function storedDevice(): Device | null {
  try {
    const stored = JSON.parse(String(storedValue(DEVICE_KEY)));
    return typeof stored?.token === "string" && typeof stored.name === "string"
      ? { token: stored.token, name: stored.name }
      : null;
  } catch (e) {
    return null;
  }
}

function initialPairing(): Pairing {
  const device = storedDevice();
  return device ? { state: "paired", ...device } : { state: "notPaired" };
}

export const pairing = signal<Pairing>(initialPairing());

/* What the open pairing screen holds. */
export type PairingScreen = {
  /** As typed or pasted. */
  code: string;
  name: string;
  underWay: boolean;
  refusal: string | null;
  /** This screen has paired the browser and has nothing left to ask. */
  done: boolean;
};

/* Null while the screen is closed. */
export const pairingScreen = signal<PairingScreen | null>(null);

export function deviceToken(): string | null {
  return pairing.value.state === "paired" ? pairing.value.token : null;
}

export function keepDevice({ token, name }: Device): void {
  storeValue(DEVICE_KEY, JSON.stringify({ token, name }));
  pairing.value = { state: "paired", token, name };
}

/* Forgets the token `dead`. A token that has replaced it since, here or in another tab, stays. */
export function forgetDevice(dead: string): void {
  if (deviceToken() !== dead) return;
  const stored = storedDevice();
  if (stored && stored.token !== dead) {
    pairing.value = { state: "paired", ...stored };
    return;
  }
  storeValue(DEVICE_KEY, null);
  pairing.value = { state: "noLongerPaired" };
}
