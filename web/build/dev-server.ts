import type { IncomingMessage } from "node:http";

import type { Plugin } from "vite";

const LOOPBACK = "127.0.0.1";
/* The board someone works with listens here, and a page under development must not act on it. */
const LIVE_PORT = "7433";

/* Serves the page from its sources, on this machine only, against the board at `address`. */
export function devServer(address: string | undefined): Plugin {
  return {
    name: "dev-server",
    // Vitest and `vite preview` are "serve" too, and neither talks to a board.
    apply: (_, { command, mode, isPreview }) =>
      command === "serve" && mode !== "test" && !isPreview,
    config: () => {
      const board = boardOrEnd(address);
      return {
        server: {
          host: LOOPBACK,
          proxy: {
            "^/api(?:[/?]|$)": {
              target: board,
              changeOrigin: true,
              headers: { origin: board },
              ws: true,
              bypass: (request) => (isFromOwnPage(request) ? undefined : false),
            },
          },
        },
      };
    },
  };
}

/* The origin of the board at `address`, which has to be named and must not be the live one. */
export function boardOrigin(address: string | undefined): string {
  if (!address)
    throw new Error(
      "Set BOARD_ADDRESS to the board to develop against, for example http://127.0.0.1:8000.",
    );
  const url = URL.parse(address);
  if (
    !url ||
    !["http:", "https:"].includes(url.protocol) ||
    url.href !== `${url.origin}/`
  )
    throw new Error(
      `BOARD_ADDRESS has to be an address like http://127.0.0.1:8000, not "${address}".`,
    );
  if (url.port === LIVE_PORT)
    throw new Error(
      `BOARD_ADDRESS must not name port ${LIVE_PORT}, which is the live board's.`,
    );
  return url.origin;
}

/* The board sees its own origin on every request passed on, so it can no longer refuse another
   site's. That has to happen here. */
export function isFromOwnPage({
  headers,
}: Pick<IncomingMessage, "headers">): boolean {
  const { origin, host } = headers;
  if (origin === undefined) return true;
  return (
    origin === `http://${host}` &&
    ["localhost", LOOPBACK].includes(URL.parse(origin)?.hostname ?? "")
  );
}

/* Vite would print an error thrown here with its stack, and the sentence says it all. */
function boardOrEnd(address: string | undefined): string {
  try {
    return boardOrigin(address);
  } catch (error) {
    console.error((error as Error).message);
    process.exit(1);
  }
}
