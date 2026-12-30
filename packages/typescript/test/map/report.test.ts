import { describe, expect, test } from 'bun:test';
import type { Layer } from '../../src/layers/layers.ts';
import type { DrawnFrame } from '../../src/map/frame-loop.ts';
import { type ReportHost, record, reportReader } from '../../src/map/report.ts';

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
      reader: async () => (recording) => {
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

  test('a layer removed, added or working for another while recording keeps its handle on its GPU time', async () => {
    const [kept, removed, added, inner] = [1, 2, 3, 4].map((id) => ({ id }) as unknown as Layer) as [
      Layer,
      Layer,
      Layer,
      Layer,
    ];
    const { map, recordings } = host(false);
    const parts = [kept, removed, added, inner].map((layer) => ({ part: 'layer' as const, layer, ms: 1 }));

    map.layers = [kept, removed];
    map.gpuTimings = () => ({ frame: 1, ms: 4, parts });
    // Removed before the end
    setTimeout(() => Object.assign(removed, { id: -1 }), 250);
    // The engine's reading, the layers of the parts as the recording names them
    map.reader = async () => (text) => {
      const recording = JSON.parse(text);

      recordings.push(recording);

      return JSON.stringify({
        gpu: { frames: 1, ms: 4, parts: recording.gpu[0].parts },
        layers: [{ gpuMs: 1 }],
        causes: [{ code: 'gpu-layer', layer: 0 }],
      });
    };

    const report = await record(map, 0.3);

    expect(recordings[0]?.gpu).toEqual([{ parts: [0, 1, 2, 3].map((layer) => ({ part: 'layer', layer, ms: 1 })) }]);
    expect(report.gpu?.parts.map((part) => part.layer)).toEqual([kept, removed, added, inner]);
    expect(report.layers).toMatchObject([{ layer: kept, gpuMs: 1 }]);
    expect(report.causes[0]?.layer).toBe(kept);
  });

  test('in JSON whole', async () => {
    const report = await record(host(true).map, 0.3);
    const json = JSON.parse(JSON.stringify(report));

    expect(json.frames).toEqual({ count: 20 });
    expect(json.seconds).toBe(0.3);
  });

  test('read by the report module, asked for once the recording is over', async () => {
    const { map, timing } = host(false);

    map.reader = () => {
      // The GPU timing is off again: nothing records any more
      expect(timing).toEqual([true, false]);

      return reportReader(new URL('../../src/generated/wasm/isard_report_bg.wasm', import.meta.url));
    };

    const report = await record(map, 0.3);

    expect(report.frames.count).toBeGreaterThan(5);
    expect(report.gpu?.parts).toEqual([{ part: 'ground', ms: 3 }]);
    expect(report.memory).toEqual({ budget: 1000, held: 10 });
  });
});
