import { defineConfig } from '@playwright/test';

const baseURL = 'http://127.0.0.1:4184';

export default defineConfig({
  testDir: './browser-tests',
  use: {
    baseURL,
    viewport: { width: 1440, height: 810 },
    launchOptions: { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE },
  },
  webServer: {
    command: 'python3 ../../tests/a4_browser_fixture.py',
    url: baseURL + '/api/v1/health',
    env: { MEDIA_HUB_BROWSER_TEST_LISTEN: new URL(baseURL).host },
    gracefulShutdown: { signal: 'SIGTERM', timeout: 5000 },
  },
});
