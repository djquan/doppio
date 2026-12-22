import { defineConfig, devices } from '@playwright/test';

const chrome = { executablePath: process.env.CHROME ?? '/usr/bin/google-chrome' };

export default defineConfig({
  testDir: 'e2e',
  testIgnore: ['screenshots/**'],
  timeout: 60_000,
  workers: 2,
  reporter: 'list',
  use: { trace: 'off', launchOptions: chrome },
  projects: [
    { name: 'desktop', use: { viewport: { width: 1280, height: 800 } } },
    { name: 'phone', use: { ...devices['Pixel 7'], viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true, launchOptions: chrome } },
  ],
});
