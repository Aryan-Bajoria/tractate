import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { mockDownloads } from "./tools/mockDownloads.ts";

const mock = process.env.VITE_MOCK === "1";
const server = "http://127.0.0.1:8787";

export default defineConfig({
  plugins: [react(), tailwindcss(), ...(mock ? [mockDownloads()] : [])],
  server: {
    proxy: mock ? undefined : { "/api": server, "/health": server },
  },
  build: {
    // Inlined data: URLs would break `Content-Security-Policy: default-src 'self'`.
    assetsInlineLimit: 0,
  },
  test: {
    environment: "jsdom",
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
