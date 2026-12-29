/**
 * The checks of the CI (.github/workflows/checks.yml) in their order, at once: each step run whatever the last gave,
 * its own output shown under a `── <step>` heading, then a summary of what passed. The Python step is left out without
 * uv, the visual tests unless asked (they take minutes). Not here, and in the CI alone: the fuzz targets
 * compiled, cargo-deny and the bill of materials.
 *
 *   bun run check              build, lint, typecheck, test, test:tools, test:qgis, test:python, docs:check, docs:site
 *   bun run check --visual     and test:visual, test:pick (the browser's steps)
 *   bun run check lint test    only these steps
 *
 * Reading the summary: a line per step, `✓` passed, `✗` failed, `–` left out (and why), with its time; then the
 * commands to run the failed ones again on their own. Exits 1 when a step failed or a name is
 * not a step.
 */
import { readArgs } from '../shared/args.ts';
import { duration } from '../shared/stats.ts';

const STEPS = [
  'build',
  'lint',
  'typecheck',
  'test',
  'test:tools',
  'test:qgis',
  'test:python',
  'docs:check',
  'docs:site',
  'test:visual',
  'test:pick',
];

/** The steps in a browser, run when asked (they take minutes) */
const BROWSER = new Set(['test:visual', 'test:pick']);

interface Outcome {
  step: string;
  status: 'passed' | 'failed' | 'left out';
  /** Its time, or why it was left out */
  note: string;
}

const args = readArgs();
const steps = STEPS.filter((step) =>
  args.named.length ? args.named.includes(step) : !BROWSER.has(step) || args.has('visual'),
);
const hasUv = Bun.which('uv') !== null;
const unknown = args.named.filter((name) => !STEPS.includes(name));

if (unknown.length) {
  console.error(`Not a step: ${unknown.join(', ')} (the steps: ${STEPS.join(', ')})`);
  process.exit(1);
}

const run = (step: string): Outcome => {
  if (step === 'test:python' && !hasUv) return { step, status: 'left out', note: 'no uv' };

  console.log(`\n── ${step}`);

  const start = performance.now();
  const { success } = Bun.spawnSync(['bun', 'run', step], { stdout: 'inherit', stderr: 'inherit' });

  return { step, status: success ? 'passed' : 'failed', note: duration((performance.now() - start) / 1000) };
};

const MARKS: Record<Outcome['status'], string> = { passed: '✓', failed: '✗', 'left out': '–' };
const outcomes = steps.map(run);
const failed = outcomes.filter((o) => o.status === 'failed');

console.log(
  [
    '',
    `Checks: ${(['passed', 'failed', 'left out'] as const).map((s) => `${outcomes.filter((o) => o.status === s).length} ${s}`).join(', ')}`,
    ...outcomes.map(({ step, status, note }) => `  ${MARKS[status]} ${step.padEnd(12)} ${status.padEnd(9)} ${note}`),
    ...(failed.length
      ? ['', 'Run a failed step again on its own:', ...failed.map(({ step }) => `  bun run ${step}`)]
      : []),
  ].join('\n'),
);
if (failed.length) process.exit(1);
