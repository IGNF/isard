/**
 * Visual regression tests of the examples and the viewer, on Playwright Test: each built example (`bun run build`
 * first) drawn in headless Chrome (SwiftShader, 640×400), every request answered from recorded fixtures, its map's
 * canvas compared with tests/visual/baseline/<name>.png. Docs: docs/contribute/visual-tests.md.
 *
 *   bun run test:visual                 every example, three at once (one in CI)
 *   bun run test:visual basic globe     only these (an example brings its views and versions)
 *   bun run test:visual --record        fetch the real URLs once and store them as fixtures (rewrites the set), one
 *                                       worker
 *   bun run test:visual --update        rewrite the baselines
 *   bun run test:visual --shard=2/5     the second fifth of them (the CI draws them on five runners at once)
 *   bun run test:visual --jobs=4        four browsers at once
 *
 * This script turns those flags into Playwright's (`--shard`, `--workers`) and the variables of
 * `scripts/test/visual/options.ts`, then runs `bunx --bun playwright test` with the configuration of playwright.config.ts;
 * any other `--` flag goes to Playwright as it is (`--headed` excepted: the tests' Chrome is a headless shell). The
 * parts, in scripts/test/visual/: `cases.ts` (what is drawn and how each case is opened), `fixtures.ts` (the recorded
 * network), `draw.ts` (a case drawn until its map is done), `compare.ts` (pixelmatch), `visual.playwright.ts` (the
 * tests), `setup.ts` (the Python versions' states), `summary.ts` (what is printed at the end).
 *
 * Reading the output: Playwright's line per case (✓ or ✘, its name, its time), then a summary: the failures and why,
 * the folder of their pictures, the command to rewrite their baselines, the warnings that do not fail, and the
 * command opening the HTML report (`bunx playwright show-report tests/visual/report`). Exits 1 when a case failed.
 */
import { readArgs } from '../shared/args.ts';

const args = readArgs();
const OURS = ['--update', '--record'];
const OURS_WITH_VALUE = ['--shard=', '--jobs='];
const shard = args.option('shard');
const jobs = args.option('jobs');
const passed = args.all.filter(
  (a) => a.startsWith('--') && !OURS.includes(a) && !OURS_WITH_VALUE.some((o) => a.startsWith(o)),
);
const run = Bun.spawnSync(
  [
    'bunx',
    '--bun',
    'playwright',
    'test',
    ...(shard ? [`--shard=${shard}`] : []),
    ...(jobs ? [`--workers=${jobs}`] : []),
    ...passed,
  ],
  {
    cwd: `${import.meta.dir}/../..`,
    stdout: 'inherit',
    stderr: 'inherit',
    env: {
      ...process.env,
      VISUAL_ONLY: args.named.join(' '),
      VISUAL_UPDATE: args.has('update') ? '1' : '',
      VISUAL_RECORD: args.has('record') ? '1' : '',
    },
  },
);

process.exit(run.exitCode ?? 1);
