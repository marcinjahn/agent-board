import type { BrowserContext } from "@playwright/test";

/**
 * Collects what no page of a test may do: fail with an error nobody caught, or ask another origin
 * for anything. Such a request is kept from leaving the computer.
 */
export async function watchForFaults(
  context: BrowserContext,
  address: string,
): Promise<string[]> {
  const faults: string[] = [];
  const { host } = new URL(address);
  const isForeign = (url: URL) =>
    /^(?:http|ws)s?:$/.test(url.protocol) && url.host !== host;

  context.on("weberror", (error) =>
    faults.push(`an uncaught error: ${error.error().stack ?? error.error()}`),
  );
  context.on("request", (request) => {
    if (isForeign(new URL(request.url())))
      faults.push(`a request to another origin: ${request.url()}`);
  });
  await context.route(isForeign, (route) => route.abort());
  await context.routeWebSocket(isForeign, (socket) => {
    faults.push(`a WebSocket to another origin: ${socket.url()}`);
    void socket.close();
  });
  return faults;
}
