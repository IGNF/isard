/**
 * Playwright's global setup, run once before the workers: the Chrome found (or downloaded) once, so that the workers
 * do not download it side by side; the Python versions' states made by their scripts (uv, the package's environment;
 * without uv they are left out, their cases skipped; in CI, a state not made fails the run), every Python case of the run at once, whatever the shard.
 */
import { mkdirSync } from 'node:fs';
import { testChrome } from '../../shared/chrome.ts';
import { casesToRun } from './cases.ts';
import { baselines, fixturesDir, only, pythonStates, root } from './options.ts';

export default async () => {
  mkdirSync(baselines, { recursive: true });
  await testChrome();

  const pythonNames = casesToRun(root, only)
    .filter((c) => c.variant === 'python')
    .map((c) => c.base);

  if (pythonNames.length === 0) return;

  const made = Bun.spawnSync(
    [
      'uv',
      '--directory',
      'packages/python',
      'run',
      'python',
      'scripts/snapshot.py',
      // Their WFS answered from the fixtures, as the TypeScript versions' requests are
      '--fixtures',
      fixturesDir,
      '--out',
      pythonStates,
      ...pythonNames,
    ],
    { cwd: root, stdout: 'inherit', stderr: 'inherit' },
  );

  if (made.success) return;
  // Skipped in CI, the Python versions would pass without having been drawn
  if (process.env.CI) throw new Error('the Python versions: their states not made (their errors above)');
  console.warn('Python versions left out: their states not made (uv? their errors above)');
};
