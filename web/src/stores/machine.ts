/* The CPU and memory of the server's machine, as the server last told them. */

import { signal } from "@preact/signals";

import type { MachineReply } from "../payloads.ts";
import type { Answered } from "../rules/answered.ts";

export const machine = signal<Answered<MachineReply>>({ kind: "awaited" });
