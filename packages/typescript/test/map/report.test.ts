import { describe, expect, test } from 'bun:test';
import type { DrawnFrame } from '../../src/map/frame-loop.ts';
import { type ReportHost, record } from '../../src/map/report.ts';

describe('a report recorded', () => {
  /** A map drawing a frame every 16 ms, 2 ms of engine each, its GPU timing turned on for the last third; the
   * recordings it was given to read (`isard_map::report` reads them, held to `tests/fixtures/map-report.json`) */
  const host = (still: boolean) => {
    const timing: boolean[] = [];
    const recordings: Record<string, unknown[]>[] = [];
    let on = false;
    const map: ReportHost = {
      layers: [],
      watch: (watcher: (frame: DrawnFrame) => void) => {
        const interval = setInterval(() => watcher({ now: performance.now(), ms: 2, still }), 16);

        return () => clearInterval(interval);
      },
      gpuTiming: () => on,
      setGpuTiming: (value: boolean) => {
        on = value;
        timing.push(value);

        return value;
      },
      gpuTimings: () =>
        on ? { frame: Math.floor(performance.now() / 16), ms: 3, parts: [{ part: 'ground', ms: 3 }] } : undefined,
      rasterStats: () => [],
      memory: () => ({ budget: 1000, held: 10, layers: [] }),
      analyse: (recording) => {
        recordings.push(JSON.parse(recording));

        return JSON.stringify({
          frames: { count: 20 },
          gpu: { frames: 1, ms: 3, parts: [{ part: 'ground', ms: 3 }] },
          layers: [],
          causes: [],
        });
      },
    };

    return { map, timing, recordings };
  };

  test('its frames, its GPU time over the last third, the timing turned off after', async () => {
    const { map, timing, recordings } = host(false);
    const report = await record(map, 0.6);
    const [{ frames = [], gpu = [] } = {}] = recordings;

    expect(frames.length).toBeGreaterThan(20);
    expect(frames[0]).toMatchObject({ ms: 2, still: false });
    expect(gpu[0]).toEqual({ parts: [{ part: 'ground', ms: 3 }] });
    expect(timing).toEqual([true, false]);
    expect(report.gpu?.parts).toEqual([{ part: 'ground', ms: 3 }]);
  });

  test('in JSON whole', async () => {
    const report = await record(host(true).map, 0.3);
    const json = JSON.parse(JSON.stringify(report));

    expect(json.frames).toEqual({ count: 20 });
    expect(json.seconds).toBe(0.3);
  });
});
