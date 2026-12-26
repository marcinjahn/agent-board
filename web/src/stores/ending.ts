/* Ending a session. */

import { signal } from "@preact/signals";

/* The sid whose End session control asks to be confirmed. */
export const endConfirm = signal<string | null>(null);

/* The timer that takes that question back. */
export const endConfirmTimer = signal<number>(0);

/* By id, the sessions whose end request is on its way, or accepted for a starting session. Each
   request is an empty object known by its identity. */
export const endRequests = signal<Record<string, object>>({});

/* The last end request that failed, with the sid it was for. */
export const endError = signal<{ sid: string; reason: string } | null>(null);
