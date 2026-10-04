import { defineConfig, devices } from '@playwright/test';

/**
 * Browser smoke tests only. The native desktop path is covered by the backend
 * lane's own integration tests; these run the real frontend bundle in Chromium.
 *
 * Browsers are installed project-scoped through PLAYWRIGHT_BROWSERS_PATH (set by
 * the `test:e2e` script), so no global cache is touched.
 */
export default defineConfig({
  testDir: './e2e',
  timeout: 45_000,
  expect: { timeout: 10_000 },
  fullyParallel: false,
  workers: 1,
  reporter: 'list',
  use: {
    baseURL: 'http://127.0.0.1:1420',
    ...devices['Desktop Chrome'],
    viewport: { width: 1440, height: 900 },
  },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'], viewport: { width: 1440, height: 900 } } },
  ],
  webServer: {
    command: 'pnpm dev',
    url: 'http://127.0.0.1:1420',
    reuseExistingServer: true,
    timeout: 120_000,
  },
});