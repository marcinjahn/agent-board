/* The registration of the board's service worker, which shows pushes and keeps the page. */

import { serverAddress } from "./server.ts";

export function registerWorker(): Promise<ServiceWorkerRegistration> {
  return navigator.serviceWorker.register(serverAddress("service-worker.js"), {
    updateViaCache: "none",
  });
}

/* Without the worker the page works as well, only not from the device. */
export function startWorker(): void {
  if ("serviceWorker" in navigator) registerWorker().catch(() => {});
}
