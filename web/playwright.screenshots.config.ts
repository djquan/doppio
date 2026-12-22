import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: 'e2e/screenshots',
  timeout: 120_000,
  workers: 1,
  reporter: 'list',
  use: {
    trace: 'off',
    launchOptions: { executablePath: process.env.CHROME ?? '/usr/bin/google-chrome' },
  },
});
