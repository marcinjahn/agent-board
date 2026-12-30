/* What one session uses of the server's machine. Each figure follows a value derived for its session
   alone, so that an answer draws only the figures that it changed. */

import { computed } from "@preact/signals";
import { useMemo } from "preact/hooks";

import { isMachineMissing, sessionFigure } from "../rules/machine-meters.ts";
import type { FigureForm } from "../rules/machine-meters.ts";
import { machine } from "../stores/machine.ts";

type FigureOf = { sid: string; ended: boolean };

function useFigure(sid: string, ended: boolean, form: FigureForm) {
  return useMemo(
    () => computed(() => sessionFigure(machine.value, sid, ended, form)),
    [sid, ended, form],
  ).value;
}

/* The end of a row's line. A live session has its room, wide enough for the widest figure, until the
   server is known to tell nothing of the machine, so that neither a first answer nor another figure
   moves the words beside it. */
export function RowFigure({
  sid,
  ended,
  form,
}: FigureOf & { form: "full" | "short" }) {
  const figure = useFigure(sid, ended, form);
  const isMissing = useMemo(
    () => computed(() => isMachineMissing(machine.value)),
    [],
  ).value;
  if (ended || isMissing) return null;
  return (
    <span class={"session-figure " + form}>
      <span>{figure}</span>
    </span>
  );
}

/* Beside the state of the session on screen. */
export function HeadFigure({ sid, ended }: FigureOf) {
  const figure = useFigure(sid, ended, "head");
  return figure === null ? null : <span class="head-figure">{figure}</span>;
}
