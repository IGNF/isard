/** The measuring lock: held while its holder lives, never waited for once it is gone */
import { afterEach, describe, expect, test } from 'bun:test';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { lockState } from './measure-lock.ts';

const folder = mkdtempSync(join(tmpdir(), 'measure-lock-'));
const lock = join(folder, 'lock');
const script = join(import.meta.dir, 'measure-lock.ts');

const lockOf = (pid?: number) => {
  mkdirSync(lock);
  if (pid !== undefined) writeFileSync(join(lock, 'pid'), String(pid));
};
/** A process that takes the lock, then runs `then` */
const measure = (then: string) =>
  Bun.spawn(
    [
      'bun',
      '-e',
      `const { takeMeasureLock } = await import('${script}'); await takeMeasureLock('${lock}', 20); ${then}`,
    ],
    { stdout: 'pipe', stderr: 'inherit' },
  );
/** A pid no process has: one that just ended */
const gone = () => Bun.spawnSync(['true']).pid;

afterEach(() => rmSync(lock, { recursive: true, force: true }));

describe('the measuring lock', () => {
  test('held while its holder lives, left once it is gone', () => {
    expect(lockState(lock)).toBe('free');
    lockOf(process.ppid);
    expect(lockState(lock)).toBe('held');
    writeFileSync(join(lock, 'pid'), String(gone()));
    expect(lockState(lock)).toBe('left');
  });

  test('without a pid: held while its holder may still be writing it, then left', () => {
    lockOf();
    expect(lockState(lock)).toBe('held');
    const old = new Date(Date.now() - 120_000);

    utimesSync(lock, old, old);
    expect(lockState(lock)).toBe('left');
  });

  test('one measure at a time among several waiting for a lock left behind, given back at the end', async () => {
    lockOf(gone());

    const log = join(folder, 'log');
    const run = `const { appendFileSync } = await import('node:fs');
      appendFileSync('${log}', 'in '); await Bun.sleep(60); appendFileSync('${log}', 'out ');`;

    const waiting = [1, 2, 3, 4, 5, 6];

    await Promise.all(waiting.map(() => measure(run).exited));
    expect(readFileSync(log, 'utf8')).toBe('in out '.repeat(waiting.length));
    expect(existsSync(lock)).toBe(false);
  });

  test('a script run by the holder measures under its lock, and leaves it to it', async () => {
    const child = `await (await import('${script}')).takeMeasureLock('${lock}', 20)`;
    const holder = measure(`
      const { exitCode } = Bun.spawnSync(['bun', '-e', ${JSON.stringify(child)}], { env: process.env, timeout: 5000 });
      console.log(exitCode, (await import('node:fs')).existsSync('${lock}'));`);

    expect((await new Response(holder.stdout).text()).trim()).toBe('0 true');
  });
});
