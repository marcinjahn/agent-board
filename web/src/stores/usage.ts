/* The usage of the subscriptions, as the server last told it. */

import { signal } from "@preact/signals";

import type { UsageReply } from "../payloads.ts";
import type { Answered } from "../rules/answered.ts";

export const usage = signal<Answered<UsageReply>>({ kind: "awaited" });
