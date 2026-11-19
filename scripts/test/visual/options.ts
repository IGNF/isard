/**
 * Where the visual tests' files are, and what a run was asked for. `bun run test:visual` (scripts/test/visual.ts) turns its
 * flags into these variables for Playwright's processes (its runner, its global setup, its workers):
 *
 * - `VISUAL_ONLY`: the names given, separated by spaces (none: every case but the opt-in ones);
 * - `VISUAL_UPDATE=1`: the baselines rewritten from what is drawn, never otherwise (Playwright's own
 *   `--update-snapshots` does nothing here);
 * - `VISUAL_RECORD=1`: the requests not recorded yet fetched and stored as fixtures, the baselines rewritten too.
 */
import { join } from 'node:path';

export const root = join(import.meta.dir, '../../..');
export const dir = join(root, 'tests/visual');
export const baselines = join(dir, 'baseline');
export const fixturesDir = join(dir, 'fixtures');
export const pythonStates = join(dir, 'python');
/** Playwright's output: each failed case's pictures, in a folder of its own */
export const out = join(dir, 'out');
/** The HTML report (`bunx playwright show-report tests/visual/report`) */
export const report = join(dir, 'report');

export const only = (process.env.VISUAL_ONLY ?? '').split(/\s+/).filter(Boolean);
export const record = process.env.VISUAL_RECORD === '1';
export const update = process.env.VISUAL_UPDATE === '1' || record;
