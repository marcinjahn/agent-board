import preact from "@preact/preset-vite";
import { defineConfig } from "vitest/config";

import { extraViews } from "./build/extra-views.ts";
import { licenceComment } from "./build/licence-comment.ts";

export default defineConfig({
  base: "./",
  plugins: [preact(), extraViews(process.env.BOARD_EXTRA_VIEWS)],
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
    include: ["tests/unit/**/*.test.js"],
  },
});
