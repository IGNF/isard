/**
 * The machine's measuring lock, taken by every script that measures (`perf`, `perf:main`, `profile`, `bench`,
 * `feature-colors`): two measures at once void each other's numbers. A folder holding its holder's pid, waited for
 * while the holder lives, given back when the process ends, Ctrl+C included. A script a holder runs (`perf:main` runs
 * `perf`) measures under the lock already taken.
 */
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export const LOCK = '/tmp/isard-perf.lock';
/** The holder's pid, given to the scripts it runs with its environment (`env: process.env`: without it, Bun passes on the
 * one the process started with) */
const HELD_BY = 'ISARD_PERF_LOCK_HOLDER';
/** A holder writes its pid as it makes the folder: one still without a pid after this long was left by hand, or by a
 * process killed between the two */
const NAMELESS_MS = 60_000;
const POLL_MS = 15_000;

const alive = (pid: number) => {
  try {
    process.kill(pid, 0);

    return true;
  } catch (error) {
    // Alive, and another user's: only its absence frees the lock
    return error instanceof Error && 'code' in error && error.code === 'EPERM';
  }
};

const holderOf = (lock: string): number => {
  const pid = join(lock, 'pid');

  return existsSync(pid) ? Number(readFileSync(pid, 'utf8')) : 0;
};

/** What a lock is to a process that wants it: its own already (or its parent's), held by another, or left behind */
export const lockState = (lock: string, now = Date.now()): 'free' | 'ours' | 'held' | 'left' => {
  const made = statSync(lock, { throwIfNoEntry: false })?.mtimeMs;

  if (made === undefined) return 'free';

  const holder = holderOf(lock);

  if (!holder) return now - made > NAMELESS_MS ? 'left' : 'held';
  if (holder === process.pid || String(holder) === process.env[HELD_BY]) return 'ours';

  return alive(holder) ? 'held' : 'left';
};

/** Takes the lock if it is free; false when another process has it. The folder is made or not, never by two at once */
const take = (lock: string): boolean => {
  try {
    mkdirSync(lock);
  } catch (error) {
    if (error instanceof Error && 'code' in error && error.code === 'EEXIST') return false;
    throw error;
  }
  writeFileSync(join(lock, 'pid'), String(process.pid));
  process.env[HELD_BY] = String(process.pid);
  process.on('exit', () => {
    if (holderOf(lock) === process.pid) rmSync(lock, { recursive: true, force: true });
  });
  // A signal ends the process without its `exit` handlers otherwise
  process.on('SIGINT', () => process.exit(130));
  process.on('SIGTERM', () => process.exit(143));

  return true;
};

/**
 * Removes a lock left behind: moved aside first, which one waiter alone manages. What was moved is checked again: a lock
 * another waiter took meanwhile is put back
 */
const clear = (lock: string) => {
  const aside = `${lock}.${process.pid}`;

  try {
    renameSync(lock, aside);
  } catch {
    return;
  }
  if (lockState(aside) === 'left') rmSync(aside, { recursive: true, force: true });
  else renameSync(aside, lock);
};

/** Waits for the lock, then holds it until the process ends */
export const takeMeasureLock = async (lock = LOCK, poll = POLL_MS): Promise<void> => {
  for (let said = false; ; ) {
    const state = lockState(lock);

    if (state === 'ours') return;
    if (state === 'left') {
      console.log(`${lock}: left by ${holderOf(lock) || 'a process that gave no pid'}, taken over`);
      clear(lock);
    }
    if (take(lock)) return;
    if (!said) console.log(`${lock} held by ${holderOf(lock) || 'a process still to say its pid'}: waiting…`);
    said = true;
    await Bun.sleep(poll);
  }
};
