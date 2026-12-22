import { defineConfig, devices } from "@playwright/test";
import { tmpdir } from "node:os";
import { join } from "node:path";

// Runs the browser against the real server: the built interface, the Rust binary, a LaTeX engine and the offline
// demo models. Scholarly indexes are replaced by recorded responses, so no request leaves the machine.
const port = 8791;
const indexes = 8792;
const index = (name: string) => `http://127.0.0.1:${indexes}/${name}`;

export default defineConfig({
  testDir: "./e2e-live",
  outputDir: "./test-results",
  reporter: [["list"]],
  timeout: 180_000,
  workers: 1,
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    trace: "off",
    ...devices["Desktop Chrome"],
    viewport: { width: 1440, height: 900 },
  },
  webServer: [
    { command: `node ../tools/fixture-indexes.mjs ${indexes}`, url: index("openalex/works"), reuseExistingServer: false },
    {
      command: "npm run build && cargo run --quiet -p server -- serve",
      url: `http://127.0.0.1:${port}/health`,
      reuseExistingServer: false,
      timeout: 900_000,
      env: {
        BIND: `127.0.0.1:${port}`,
        PUBLIC_URL: `http://127.0.0.1:${port}`,
        DATA_DIR: join(tmpdir(), `tractate-live-${Date.now()}`),
        DEMO_DELAY_MS: "20",
        OPENALEX_URL: index("openalex"),
        CROSSREF_URL: index("crossref"),
        ARXIV_URL: index("arxiv"),
      },
    },
  ],
});
