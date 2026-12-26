import preact from "@preact/preset-vite";
import { defineConfig } from "vitest/config";

import { devServer } from "./build/dev-server.ts";
import { extraViews } from "./build/extra-views.ts";
import { licenceComment } from "./build/licence-comment.ts";

export default defineConfig({
  base: "./",
  plugins: [
    preact(),
    extraViews(process.env.BOARD_EXTRA_VIEWS),
    devServer(process.env.BOARD_ADDRESS),
  ],
  build: {
    target: "esnext",
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
    sourcemap: false,
    cssMinify: false,
    rolldownOptions: {
      output: {
        codeSplitting: false,
        postBanner: licenceComment("@xterm/xterm"),
      },
    },
  },
  test: {
    environment: "node",
    include: ["tests/unit/**/*.test.{js,ts}"],
  },
});
