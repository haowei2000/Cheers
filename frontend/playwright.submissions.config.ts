import { defineConfig } from "@playwright/test";
import { env } from "node:process";
import { createServer } from "node:net";

// A fresh loopback port per run; no Gateway/shared database or credentials.
let origin = env.CHEERS_SUBMISSION_TEST_ORIGIN;
if (!origin) {
  const reserve = createServer();
  await new Promise<void>((resolve) => reserve.listen(0, "127.0.0.1", resolve));
  const address = reserve.address();
  if (!address || typeof address === "string") throw new Error("Could not reserve the browser test port");
  origin = `http://127.0.0.1:${address.port}`;
  await new Promise<void>((resolve, reject) => reserve.close((error) => error ? reject(error) : resolve()));
  // Workers re-import this config. Reuse the runner's reserved origin.
  env.CHEERS_SUBMISSION_TEST_ORIGIN = origin;
}
const target = new URL(origin);
if (target.protocol !== "http:" || target.hostname !== "127.0.0.1" || !target.port || target.pathname !== "/" || target.username || target.password || target.search || target.hash) {
  throw new Error("Submission browser tests require an isolated HTTP loopback origin with a port.");
}
const port = target.port;
const engines = (env.CHEERS_SUBMISSION_BROWSERS ?? "chromium").split(",");
if (!engines.length || engines.some((engine) => !["chromium", "firefox", "webkit"].includes(engine)) || new Set(engines).size !== engines.length) {
  throw new Error("CHEERS_SUBMISSION_BROWSERS must list distinct chromium, firefox or webkit engines.");
}
export default defineConfig({
  testDir: "./e2e",
  testMatch: ["submissionRecovery.browser.ts", "submissionUI.browser.ts"],
  workers: 1,
  retries: 0,
  forbidOnly: true,
  timeout: 30_000,
  globalTimeout: 180_000,
  reporter: "list",
  outputDir: "./test-results/submissions",
  use: { baseURL: origin, headless: true, serviceWorkers: "block" },
  projects: engines.map((engine) => ({ name: engine, use: { browserName: engine as "chromium" | "firefox" | "webkit",
    ...(engine === "chromium" && env.E2E_BROWSER_CHANNEL ? { channel: env.E2E_BROWSER_CHANNEL } : {}) } })),
  webServer: {
    command: `pnpm exec vite --host 127.0.0.1 --port ${port} --strictPort`,
    url: `${origin}/e2e/fixtures/submissions.html`,
    reuseExistingServer: false,
    timeout: 60_000,
    env: { VITE_API_BASE_URL: "/cheers/api/v1", VITE_PUBLIC_BASE_PATH: "/" },
    gracefulShutdown: { signal: "SIGTERM", timeout: 5_000 },
  },
});
