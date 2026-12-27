import { expect, test } from "./support/test";

test("the service worker and the manifest load from their fixed addresses", { tag: "@any-size" }, async ({
  page,
  request,
}) => {
  await page.goto("/");
  await expect(page.locator('link[rel="manifest"]')).toHaveJSProperty(
    "href",
    new URL("/manifest.webmanifest", page.url()).href,
  );

  const worker = await request.get("/service-worker.js");
  expect(worker.status()).toBe(200);
  expect(worker.headers()["content-type"]).toMatch(/^text\/javascript\b/);

  const manifest = await request.get("/manifest.webmanifest");
  expect(manifest.status()).toBe(200);
  expect(manifest.headers()["content-type"]).toBe("application/manifest+json");
  const { start_url, scope, icons } = await manifest.json();
  expect({ start_url, scope }).toEqual({ start_url: "./", scope: "./" });
  for (const { src, type } of icons) {
    const icon = await request.get(`/${src}`);
    expect(icon.status(), src).toBe(200);
    expect(icon.headers()["content-type"], src).toContain(type);
  }
});

test("the page registers the service worker for everything below its root", { tag: "@any-size" }, async ({
  page,
  context,
  board,
}) => {
  await context.grantPermissions(["notifications"]);
  /* No browser is subscribed, and none asks a push service for anything. */
  await page.addInitScript(() => {
    Object.assign(PushManager.prototype, {
      getSubscription: () => Promise.resolve(null),
      subscribe: () => Promise.reject(new Error("no push service")),
    });
  });
  await page.route("**/api/push", (route) =>
    route.fulfill({ json: { on: true, maySubscribe: true, publicKey: "BA" } }),
  );

  await page.goto("/");

  const registration = await page.evaluate(async () => {
    const { scope, active, updateViaCache } =
      await navigator.serviceWorker.ready;
    return { scope, script: active?.scriptURL, updateViaCache };
  });
  const root = new URL("/", board.address).href;
  expect(registration).toEqual({
    scope: root,
    script: `${root}service-worker.js`,
    updateViaCache: "none",
  });
});
