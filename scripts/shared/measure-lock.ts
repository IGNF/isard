/**
 * The machine's measuring lock, taken by every script that measures (`perf`, `perf:main`, `profile`, `bench`,
 * `feature-colors`): two measures at once void each other's numbers. A folder holding its holder's pid, waited for
 * while the holder lives, given back when the process ends, Ctrl+C included. A script a holder runs (`perf:main` runs
 * `perf`) measures under the lock already taken.
 */
import { mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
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
    return isError(error, 'EPERM');
  }
};

const isError = (error: unknown, code: string) => error instanceof Error && 'code' in error && error.code === code;

const holderOf = (lock: string): number => {
  try {
    return Number(readFileSync(join(lock, 'pid'), 'utf8'));
  } catch (error) {
    // No pid yet, or the lock given back since it was seen
    if (isError(error, 'ENOENT')) return 0;
    throw error;
  }
};

/** What a lock is to a process that wants it: its own already (or its parent's), held by another, or left behind */
export const lockState = (lock: string, now = Date.now()): 'free' | 'ours' | 'held' | 'left' => {
  const since = statSync(lock, { throwIfNoEntry: false })?.mtimeMs;

  if (since === undefined) return 'free';

  const holder = holderOf(lock);

  if (!holder) return now - since > NAMELESS_MS ? 'left' : 'held';
  if (holder === process.pid || String(holder) === process.env[HELD_BY]) return 'ours';

  return alive(holder) ? 'held' : 'left';
};

/** Makes a folder; false when it is there already. It is made or not, never by two processes at once */
const made = (folder: string): boolean => {
  try {
    mkdirSync(folder);

    return true;
  } catch (error) {
    if (isError(error, 'EEXIST')) return false;
    throw error;
  }
};

/** Takes the lock if it is free; false when another process has it */
const take = (lock: string): boolean => {
  if (!made(lock)) return false;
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
 * Removes a lock left behind, by one waiter at a time (the folder `<lock>.clearing`). Its state is read again there:
 * another waiter may have cleared and taken it since, and a lock held is never touched
 */
const clear = (lock: string) => {
  const clearing = `${lock}.clearing`;

  if (!made(clearing)) {
    // Held for a few milliseconds: older, its process was killed meanwhile. Removed for the next try
    const since = statSync(clearing, { throwIfNoEntry: false })?.mtimeMs ?? Date.now();

    if (Date.now() - since > NAMELESS_MS) rmSync(clearing, { recursive: true, force: true });

    return;
  }

  try {
    if (lockState(lock) === 'left') rmSync(lock, { recursive: true, force: true });
  } finally {
    rmSync(clearing, { recursive: true, force: true });
  }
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
