/** The GPU timings `bun run profile` keeps: each frame of the map counted once */
import { describe, expect, test } from 'bun:test';
import { eachTimingOnce } from './gpu-timings.ts';

/** What the reader keeps of the timings a page is given frame after frame */
const kept = (frames: (number | undefined)[]) => {
  const once = eachTimingOnce();

  return frames.map((frame) => once(frame === undefined ? undefined : { frame })?.frame);
};

describe('GPU timings', () => {
  test('a timing given over several page frames in a row is counted once', () => {
    expect(kept([7, 7, 7, 7, 8, 8, 8])).toEqual([7, undefined, undefined, undefined, 8, undefined, undefined]);
  });

  test('a page frame without a timing does not make the last one count again', () => {
    expect(kept([undefined, 7, undefined, 7])).toEqual([undefined, 7, undefined, undefined]);
  });

  test('it works from its source text alone, as the page runs it', () => {
    const once: ReturnType<typeof eachTimingOnce> = new Function(`return (${eachTimingOnce})()`)();

    expect([once({ frame: 1 }), once({ frame: 1 }), once({ frame: 2 })]).toEqual([
      { frame: 1 },
      undefined,
      { frame: 2 },
    ]);
  });
});
