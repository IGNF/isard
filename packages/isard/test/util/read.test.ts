import { describe, expect, test } from 'bun:test';
import { readAtMost } from '../../src/util/read.ts';

/** A response whose body comes in chunks, with no length told */
const streamed = (chunks: number[][]) =>
  new Response(
    new ReadableStream<Uint8Array>({
      start(controller) {
        chunks.forEach((c) => {
          controller.enqueue(Uint8Array.from(c));
        });
        controller.close();
      },
    }),
  );

describe('readAtMost', () => {
  test('a body within the limit, whole', async () => {
    expect([...((await readAtMost(streamed([[1, 2], [3]]), 3)) ?? [])]).toEqual([1, 2, 3]);
  });

  test('a body past the limit: none, its reading stopped', async () => {
    expect(await readAtMost(streamed([[1, 2], [3, 4], [5]]), 3)).toBeUndefined();
  });
});
