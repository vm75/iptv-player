import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './browser-tests',
  use: {
    baseURL: 'http://127.0.0.1:4190',
    viewport: { width: 1440, height: 810 },
    launchOptions: { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE },
  },
  webServer: {
    command: 'python3 ../../tests/a4_browser_fixture.py',
    url: 'http://127.0.0.1:4190/api/v1/health',
    gracefulShutdown: { signal: 'SIGTERM', timeout: 5000 },
  },
});
