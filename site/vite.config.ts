import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  base: "/adrenaline/",
  plugins: [react()],
  build: { assetsInlineLimit: 0 },
  test: { testTimeout: 60_000, hookTimeout: 60_000, maxConcurrency: 2 },
});
