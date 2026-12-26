/* The queries of the program in the terminal, which only one of its viewers may answer. */

import type { IFunctionIdentifier } from "@xterm/xterm";

import type { OpenTerminal } from "./stores/terminal.ts";

type Params = (number | number[])[];

const WINDOW_REPORTS: (number | number[] | undefined)[] = [11, 13, 14, 15, 16, 18, 19, 20, 21];

function bare(params: Params): boolean {
  return params.length === 0 || (params.length === 1 && params[0] === 0);
}

function any(): boolean {
  return true;
}

function windowReport(params: Params): boolean {
  return WINDOW_REPORTS.includes(params[0]);
}

function parameterReport(params: Params): boolean {
  return bare(params) || (params.length === 1 && params[0] === 1);
}

const CSI_QUERIES: [IFunctionIdentifier, (params: Params) => boolean][] = [
  [{ final: "c" }, bare],
  [{ prefix: ">", final: "c" }, bare],
  [{ prefix: "=", final: "c" }, bare],
  [{ final: "n" }, any],
  [{ prefix: "?", final: "n" }, any],
  [{ intermediates: "$", final: "p" }, any],
  [{ prefix: "?", intermediates: "$", final: "p" }, any],
  [{ prefix: "?", final: "u" }, bare],
  [{ prefix: ">", final: "q" }, bare],
  [{ final: "t" }, windowReport],
  [{ final: "x" }, parameterReport],
  [{ prefix: "?", final: "m" }, any],
];

const OSC_QUERIES = [4, 5, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 52];

/* The session host sends terminal queries only to the responder, yet a query already on its
   way when this viewer stops being the responder still arrives, so the emulator answers only
   while this viewer is the responder. The queries are those the session host filters. */
export function answerQueriesOnlyAsResponder(open: OpenTerminal): void {
  const { parser } = open.term;
  const swallow = () => !open.responder;
  for (const [id, asks] of CSI_QUERIES) {
    parser.registerCsiHandler(id, (params) => asks(params) && swallow());
  }
  parser.registerEscHandler({ final: "Z" }, swallow);
  parser.registerDcsHandler({ intermediates: "$", final: "q" }, swallow);
  parser.registerDcsHandler({ intermediates: "+", final: "q" }, swallow);
  for (const ident of OSC_QUERIES) {
    parser.registerOscHandler(ident, (data) => data.split(";").pop() === "?" && swallow());
  }
}
