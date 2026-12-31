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

test('more requests than connections to a slow server: each waits its turn, none given up', async () => {
  jest.useFakeTimers();

  const connections = 6;
  const queue: (() => void)[] = [];
  let open = 0;
  const next = () => {
    if (open === connections) return;

    const start = queue.shift();

    if (!start) return;
    open += 1;
    start();
  };

  // As a browser over HTTP/1.1: a request past the connections leaves once another is answered, 10 s after it left
  globalThis.fetch = ((_url: string, { signal }: RequestInit) =>
    new Promise((resolve, reject) => {
      signal?.addEventListener('abort', () => reject(signal.reason));
      queue.push(() =>
        setTimeout(() => {
          open -= 1;
          resolve(new Response('ok'));
          next();
        }, 10_000),
      );
      next();
    })) as typeof fetch;

  const tiles = Promise.allSettled(Array.from({ length: 48 }, (_, i) => request(`https://slow.test/${i}`)));

  for (let turn = 0; turn < 48 / connections; turn += 1) {
    jest.advanceTimersByTime(10_000);
    // The answers reach their requests
    for (let step = 0; step < 10; step += 1) await Promise.resolve();
  }
  expect((await tiles).filter(({ status }) => status === 'rejected')).toEqual([]);
});

test('requests to a hung server fail together, whatever another server answers', async () => {
  jest.useFakeTimers();
  globalThis.fetch = ((url: string, { signal }: RequestInit) =>
    url.startsWith('https://live.test')
      ? Promise.resolve(new Response('ok'))
      : new Promise((_, reject) => signal?.addEventListener('abort', () => reject(signal.reason)))) as typeof fetch;

  const hung = Promise.allSettled([request('https://hung.test/1'), request('https://hung.test/2')]);

  jest.advanceTimersByTime(ANSWER_TIMEOUT_MS / 2);
  await request('https://live.test/1');
  jest.advanceTimersByTime(ANSWER_TIMEOUT_MS / 2);
  expect((await hung).map(({ status }) => status)).toEqual(['rejected', 'rejected']);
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
