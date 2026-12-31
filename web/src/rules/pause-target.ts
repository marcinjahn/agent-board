/* Which sessions "Pause all" is pressed for. */

import { SESSION_TAGS } from "./session-tag.ts";
import type { SessionTag } from "./session-tag.ts";

/* The sessions of this session tag, or all of them where null. */
export type PauseTarget = SessionTag | null;

export const PAUSE_TARGETS: readonly PauseTarget[] = [null, ...SESSION_TAGS];
