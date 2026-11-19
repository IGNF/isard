/**
 * The visual tests on Playwright Test (scripts/test/visual/visual.playwright.ts; docs/contribute/visual-tests.md). Run
 * them by `bun run test:visual` (scripts/test/visual.ts: names, --update, --record, --shard=i/n, --jobs=N), or by
 * `bunx --bun playwright test` as the CI does.
 */
import { defineConfig, type ReporterDescription } from '@playwright/test';

const ci = Boolean(process.env.CI);
/** A recording runs one worker: its manifest holds every request, and the recorded servers limit requests */
const record = process.env.VISUAL_RECORD === '1';
const summary: ReporterDescription = ['./scripts/test/visual/summary.ts'];

export default defineConfig({
  testDir: 'scripts/test/visual',
  testMatch: 'visual.playwright.ts',
  globalSetup: './scripts/test/visual/setup.ts',
  // Each case's folder: the pictures of a failure (-expected, -actual, -diff)
  outputDir: 'tests/visual/out',
  fullyParallel: true,
  // One Chrome per worker. SwiftShader draws on the CPU, each Chrome on several threads: three keep a laptop's cores
  // busy without a page timing out; the CI's runners have two cores, one each (five runners at once)
  workers: record || ci ? 1 : 3,
  retries: 0,
  // The wait gives up at 90 s, then the picture and its comparison
  timeout: 180_000,
  // The baselines are written by the tests when asked (VISUAL_UPDATE), never by Playwright's snapshots
  updateSnapshots: 'none',
  reporter: ci
    ? [['list'], ['blob', { outputDir: 'tests/visual/blob' }], summary]
    : [['list'], ['html', { open: 'never', outputFolder: 'tests/visual/report' }], summary],
});
