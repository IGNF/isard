/**
 * The checks of the CI (.github/workflows/checks.yml) in their order, at once: each step run whatever the last gave, then
 * a table of what passed. The Python step is left out without uv, the visual tests unless asked (they take minutes).
 *
 *   bun run check              build, lint, typecheck, test, test:tools, test:qgis, test:python, docs:check, docs:site
 *   bun run check --visual     and test:visual
 *   bun run check lint test    only these steps
 */

const args = process.argv.slice(2);
const named = args.filter((a) => !a.startsWith('--'));
const steps = [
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
].filter((step) => (named.length ? named.includes(step) : step !== 'test:visual' || args.includes('--visual')));
const hasUv = Bun.which('uv') !== null;

const results = steps.map((step) => {
  if (step === 'test:python' && !hasUv) return { step, result: 'left out (no uv)', ok: true };

  console.log(`\n── ${step}`);

  const start = performance.now();
  const run = Bun.spawnSync(['bun', 'run', step], { stdout: 'inherit', stderr: 'inherit' });
  const seconds = ((performance.now() - start) / 1000).toFixed(0);

  return { step, result: `${run.success ? 'ok' : 'FAILED'} (${seconds} s)`, ok: run.success };
});

console.log('');
console.table(Object.fromEntries(results.map(({ step, result }) => [step, result])));
if (results.some(({ ok }) => !ok)) process.exit(1);
