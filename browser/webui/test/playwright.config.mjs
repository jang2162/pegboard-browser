// Headless browsers and made-up data; no Pegboard, no daemon. The same tests run on the page as
// it is today ("off") and with the pilot ("on").
import {defineConfig, devices} from '@playwright/test';

const PORTS = {off: 4171, on: 4172};
const engines = {
  chromium: devices['Desktop Chrome'],
  webkit: devices['Desktop Safari'],
  firefox: devices['Desktop Firefox'],
};

export default defineConfig({
  testDir: '.',
  outputDir: '../test-results',
  timeout: 30000,
  workers: 5,
  fullyParallel: true,
  reporter: 'list',
  projects: Object.entries(engines).flatMap(([engine, use]) =>
    Object.entries(PORTS).map(([mode, port]) => ({
      name: `${engine}-${mode}`,
      metadata: {mode},
      use: {...use, locale: 'ko-KR', timezoneId: 'Asia/Seoul', baseURL: `http://127.0.0.1:${port}`},
    })),
  ),
  webServer: Object.entries(PORTS).map(([mode, port]) => ({
    command: `node server.mjs ${mode} ${port}`,
    port,
    reuseExistingServer: false,
  })),
});
