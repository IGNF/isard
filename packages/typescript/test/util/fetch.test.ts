/** The time a server has to answer the page's own requests */
import { afterEach, expect, jest, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { ANSWER_TIMEOUT_MS, request } from '../../src/util/fetch.ts';

const original = globalThis.fetch;

afterEach(() => {
  jest.useRealTimers();
  globalThis.fetch = original;
});

/** A server that never answers: its request rejected with its signal's reason */
const silent = () => {
  globalThis.fetch = ((_url: string, { signal }: RequestInit) =>
    new Promise((_, reject) => signal?.addEventListener('abort', () => reject(signal.reason)))) as typeof fetch;
};

test('a server silent past the limit: the request fails, saying so', async () => {
  jest.useFakeTimers();
  silent();

  const failure = request('https://a.test/x').catch((error: unknown) => error);

  jest.advanceTimersByTime(ANSWER_TIMEOUT_MS);
  expect(await failure).toMatchObject({ name: 'TimeoutError', message: 'isard: https://a.test/x: no answer in 30 s' });
});

test("the caller's own cancellation stays one", async () => {
  silent();

  const controller = new AbortController();
  const failure = request('https://a.test/x', { signal: controller.signal }).catch((error: unknown) => error);

  controller.abort();
  expect(await failure).toMatchObject({ name: 'AbortError' });
});

test('once answered, the body takes the time it needs', async () => {
  jest.useFakeTimers();

  const asked: (AbortSignal | null | undefined)[] = [];

  globalThis.fetch = (async (_url: string, { signal }: RequestInit) => {
    asked.push(signal);

    return new Response('ok');
  }) as unknown as typeof fetch;

  await request('https://a.test/x');
  jest.advanceTimersByTime(10 * ANSWER_TIMEOUT_MS);
  expect(asked.map((signal) => signal?.aborted)).toEqual([false]);
});

test("the limit is the native client's", () => {
  const source = readFileSync(
    new URL('../../../../crates/systems/system/src/ports/fetch.rs', import.meta.url),
    'utf8',
  );
  const seconds = /const SILENCE: Duration = Duration::from_secs\((\d+)\)/.exec(source)?.[1];

  expect(ANSWER_TIMEOUT_MS).toBe(Number(seconds) * 1000);
});
