/** The scripts that open a browser refuse arguments they cannot serve before it starts, and exit 1 */
import { expect, test } from 'bun:test';
import { join } from 'node:path';

const root = join(import.meta.dir, '../..');

/** A script run with arguments it must refuse. It is given no Chrome, so that one it accepted would start none */
const refusal = (script: string, args: string[]) => {
  const { exitCode, stderr } = Bun.spawnSync(['bun', join(root, script), ...args], {
    cwd: root,
    env: { ...process.env, CHROME_PATH: '/no-chrome' },
  });

  return { exitCode, said: stderr.toString() };
};

test('port without an example says how to name one', () => {
  const { exitCode, said } = refusal('scripts/test/port.ts', []);

  expect(exitCode).toBe(1);
  expect(said).toContain('bun run port basic');
});

test('port refuses an example that is not built', () => {
  const { exitCode, said } = refusal('scripts/test/port.ts', ['no-such-example']);

  expect(exitCode).toBe(1);
  expect(said).toContain('Not built: no-such-example');
});

test('bench refuses an engine the scene does not have', () => {
  const { exitCode, said } = refusal('scripts/perf/bench.ts', ['relief', '--engines=isard,cezium']);

  expect(exitCode).toBe(1);
  expect(said).toContain('no engine cezium');
});
