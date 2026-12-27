import { describe, expect, test } from 'bun:test';
import type { DrawnFrame } from '../../src/map/frame-loop.ts';
import { type ReportHost, record } from '../../src/map/report.ts';

describe('a report recorded', () => {
  /** A map drawing a frame every 16 ms, 2 ms of engine each, its GPU timing turned on for the last third */
  const host = (still: boolean): ReportHost & { timing: boolean[] } => {
    const timing: boolean[] = [];
    let on = false;

    return {
      timing,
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
    };
  };

  test('its frames, its GPU time over the last third, the timing turned off after', async () => {
    const map = host(false);
    const report = await record(map, 0.6);

    expect(report.frames.count).toBeGreaterThan(20);
    expect(report.frames.fps).toBe(Math.round(1000 / report.frames.interval.mean));
    expect(report.frames.fps).toBeGreaterThan(30);
    expect(report.frames.cpuMs.median).toBe(2);
    expect(report.gpu?.parts).toEqual([{ part: 'ground', ms: 3 }]);
    expect(map.timing).toEqual([true, false]);
    expect(report.causes).toEqual([]);
  });

  test('in JSON whole', async () => {
    const report = await record(host(true), 0.3);
    const json = JSON.parse(JSON.stringify(report));

    expect(json.frames.still).toBe(report.frames.count);
    expect(json.seconds).toBe(0.3);
  });
});
