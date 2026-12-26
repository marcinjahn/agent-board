/* The form that starts a session, and the starts this page made. */

import { signal } from "@preact/signals";

export type StartForm = {
  /** "hidden" keeps what the form holds. */
  form: "closed" | "shown" | "hidden";
  /** Counts the openings and closings, so a late reply finds its panel gone. */
  generation: number;
};

export const start = signal<StartForm>({ form: "closed", generation: 0 });

/* By id, the directory asked for and the warning. */
export const startsMade = signal<Record<string, { asked: string; warning: string }>>({});
