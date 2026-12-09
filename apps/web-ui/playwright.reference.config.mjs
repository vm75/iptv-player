import { fileURLToPath } from 'node:url';

// Run with the reference project's Playwright and cwd so its fixtures and media exports stay authoritative.
export default {
  testDir: '../../mockup/tests',
  outputDir: './reference-results',
  use: {
    baseURL: 'http://127.0.0.1:4180',
    viewport: { width: 1440, height: 810 },
    launchOptions: {
      executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE,
      args: ['--disable-lcd-text'],
    },
  },
  webServer: {
    command: 'npm run dev -- --host 127.0.0.1 --port 4180 --strictPort',
    cwd: fileURLToPath(new URL('.', import.meta.url)),
    url: 'http://127.0.0.1:4180',
  },
};
