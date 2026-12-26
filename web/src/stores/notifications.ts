/* The notification switches and the subscription to push notifications. */

import { signal } from "@preact/signals";

import type { PushReply } from "../payloads.ts";
import type { Notice } from "../rules/notification-rules.ts";

/* A tap on a notification switch is being carried out. */
export const notifyAsking = signal(false);

/* The last good answer of GET api/push. */
export const pushHost = signal<PushReply | null>(null);

/* Why the last subscribing failed, "" for no reason given. */
export const pushFailure = signal<string | null>(null);

/* The promise of the openPush() under way. */
export const pushOpening = signal<Promise<void> | null>(null);

/* The notices of the previous poll, null before the first. */
export const lastNotices = signal<Notice[] | null>(null);
