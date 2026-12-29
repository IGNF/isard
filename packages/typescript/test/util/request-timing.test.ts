/** The requests a report records, from the browser's resource timings */
import { afterAll, expect, test } from 'bun:test';
import { recordRequests } from '../../src/util/request-timing.ts';
import { setGlobals } from '../shared/fakes.ts';

type Batch = (list: { getEntries: () => unknown[] }) => void;

const observed: { batch: Batch | undefined } = { batch: undefined };

class Timing {
  transferSize = 10;
  responseStatus = 200;
  constructor(
    readonly name: string,
    readonly duration: number,
  ) {}
}

afterAll(
  setGlobals({
    PerformanceResourceTiming: Timing,
    PerformanceObserver: class {
      constructor(batch: Batch) {
        observed.batch = batch;
      }
      observe() {}
      disconnect() {}
    },
  }),
);

test('a request given up (its end 0, its duration negative) is not counted', () => {
  const end = recordRequests();

  observed.batch?.({ getEntries: () => [new Timing('https://t/a', 40), new Timing('https://t/b', -5_120)] });
  expect(end()).toEqual([{ url: 'https://t/a', ms: 40, bytes: 10, status: 200 }]);
});
