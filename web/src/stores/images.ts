/* The images given to the shown session that are not in its prompt yet. */

import { signal } from "@preact/signals";

import { PendingImages, type ImageIntake } from "../rules/image-attach.ts";
import type { PendingPlacement } from "../rules/page-layout.ts";

/* Makes images ready for the shown session. `image-handover.ts` sets it once, with its own way to
   prepare an image, and it is changed in place. */
export const intake = signal<ImageIntake<File> | null>(null);

/* The shown session's, like the message box's text. It is changed in place. */
export const pending = signal(new PendingImages<File>());

/* A Send is putting images into the prompt. */
export const sending = signal(false);

/* The room the row of pending images takes must not change. */
export const pendingHeld = signal(false);

/* What PageLayout.pendingRow() returned last. */
export const pendingPlacement = signal<PendingPlacement | null>(null);

/* The open file chooser belongs to a session no longer shown. */
export const pickerStale = signal(false);

/* The sentence the image status was last given, without the refusals it shows with it. */
export const statusGiven = signal<string | null>(null);

/* The image status is about work that still goes on. */
export const statusUnderWay = signal(false);

/* Sentences the image status shows whenever no such work goes on. */
export const imageRefusals = signal<string[]>([]);
