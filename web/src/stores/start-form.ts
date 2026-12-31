/* The form that starts a session, and the starts this page made. */

import { signal } from "@preact/signals";

import type { StartWay, WindowChoice } from "../rules/start-window.ts";

export type StartForm = {
  /** "hidden" keeps what the form holds. */
  form: "closed" | "shown" | "hidden";
  /** Counts the openings and closings, so a late reply finds its form gone. */
  generation: number;
};

export const start = signal<StartForm>({ form: "closed", generation: 0 });

/* What the server said when the form opened of what may be started. */
export type StartOffer = StartWay & {
  windowChoice: WindowChoice;
  home: string;
  recentDirectories: string[];
  /** The usual one first. */
  locations: string[];
  cageModes: string[];
  /** Undefined where there is none to choose. */
  cageMode: string | undefined;
};

/* Null until the server has answered; `problem` says why it did not. */
export const offer = signal<StartOffer | { problem: string } | null>(null);

/* How the start goes that was asked for last; null before the first. */
export const course = signal<
  "running" | { failure: string; output: string } | null
>(null);

export type Listing = {
  path: string;
  parent: string | null;
  directories: string[];
};

export type DirectoryBrowser = {
  open: boolean;
  /** The last directory that was listed. */
  listing: Listing | null;
  /** The first listing since the browser opened is awaited. */
  loading: boolean;
  /** Why the last request listed nothing. */
  problem: string;
  /** Counts the answers shown, each of which makes the content anew. */
  answers: number;
  /** Counts the requests and closings, so a late listing changes nothing. */
  requests: number;
};

export const browser = signal<DirectoryBrowser>({
  open: false,
  listing: null,
  loading: false,
  problem: "",
  answers: 0,
  requests: 0,
});

/* By id, the directory asked for. */
export const startsMade = signal<Record<string, { asked: string }>>({});
