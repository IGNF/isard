import { describe, expect, test } from 'bun:test';
import type { DrawnFrame } from '../../src/map/frame-loop.ts';
import { causesOf, limitOf, type ReportHost, record } from '../../src/map/report.ts';
import type { MapReport } from '../../src/types.ts';

/** A report of a map drawing smoothly, nothing found: each test changes what it looks at */
const smooth = (): Omit<MapReport, 'causes' | 'limit' | 'toJSON'> => ({
  seconds: 5,
  renderer: 'webgpu',
  frames: {
    count: 300,
    fps: 60,
    interval: { mean: 16.7, median: 16.7, p95: 17, worst: 20 },
    cpuMs: { mean: 1, median: 1, p95: 2, worst: 4 },
    still: 0,
  },
  gpu: { frames: 100, ms: 5, parts: [] },
  longTasks: { count: 0, ms: 0, worst: 0 },
  requests: { count: 0, bytes: 0, failed: 0, hosts: [] },
  layers: [],
  memory: { budget: 1000, held: 100 },
});

const codes = (report: Omit<MapReport, 'causes' | 'limit' | 'toJSON'>) => causesOf(report).map((c) => c.code);

describe('the causes of a report', () => {
  test('a smooth map has none', () => {
    expect(codes(smooth())).toEqual([]);
  });

  test('slow frames waiting on the GPU', () => {
    const report = smooth();

    report.frames = { ...report.frames, fps: 25, interval: { mean: 40, median: 40, p95: 50, worst: 60 } };
    report.gpu = { frames: 100, ms: 38, parts: [] };
    expect(codes(report).sort()).toEqual(['gpu-bound', 'slow-frames']);
  });

  test('slow frames waiting on the main thread', () => {
    const report = smooth();

    report.frames = { ...report.frames, fps: 30, interval: { mean: 33, median: 33, p95: 40, worst: 50 } };
    report.frames.cpuMs = { mean: 20, median: 20, p95: 25, worst: 30 };
    expect(codes(report).sort()).toEqual(['cpu-bound', 'slow-frames']);
  });

  test("frames under the display's rate waiting on the GPU, not yet slow", () => {
    const report = smooth();

    // 40 a second, the GPU's 26 ms a frame taking them (Firefox's WebGPU on an integrated GPU)
    report.frames = { ...report.frames, fps: 40, interval: { mean: 25, median: 25, p95: 48, worst: 62 } };
    report.gpu = { frames: 100, ms: 26, parts: [] };
    expect(causesOf(report).map((c) => [c.code, c.severity])).toEqual([['gpu-bound', 'medium']]);
  });

  test('frames alternating between one and two refreshes, judged on their mean', () => {
    const report = smooth();

    // A median of one refresh hides a frame of two every other time: 44 a second, the GPU's 23 ms taking them
    report.frames = { ...report.frames, fps: 44, interval: { mean: 22.6, median: 16.7, p95: 33.4, worst: 50 } };
    report.gpu = { frames: 100, ms: 23.3, parts: [] };
    expect(codes(report)).toEqual(['gpu-bound']);
    expect(limitOf(report, causesOf(report)).message).toBe('the GPU: 23.3 ms of work for a frame every 22.6 ms');
  });

  test('a standing map redrawn all the time', () => {
    const report = smooth();

    report.frames.still = 250;
    expect(codes(report)).toEqual(['still-frames']);
  });

  test('a slow WMS server whose requests fail', () => {
    const report = smooth();

    report.requests.hosts = [
      {
        host: 'wms.example.org',
        requests: 20,
        bytes: 0,
        failed: 4,
        ms: { mean: 1800, median: 1500, p95: 3000, worst: 4000 },
        wms: true,
      },
    ];
    expect(codes(report).sort()).toEqual(['failed-requests', 'slow-server', 'wms']);
  });

  test('the main thread held, a GPU memory full, the WebGL2 fallback', () => {
    const report = smooth();

    report.longTasks = { count: 3, ms: 900, worst: 600 };
    report.memory = { budget: 1000, held: 950 };
    report.renderer = 'webgl2';
    expect(codes(report)).toEqual(['long-tasks', 'memory-full', 'webgl2']);
  });

  test('the most severe first', () => {
    const report = smooth();

    report.renderer = 'webgl2';
    report.longTasks = { count: 1, ms: 700, worst: 700 };
    expect(causesOf(report).map((c) => c.severity)).toEqual(['high', 'low']);
  });
});

describe('what holds a map back', () => {
  const limit = (report: Omit<MapReport, 'causes' | 'limit' | 'toJSON'>) => limitOf(report, causesOf(report)).by;
  const slow = () => {
    const report = smooth();

    report.frames = { ...report.frames, fps: 25, interval: { mean: 40, median: 40, p95: 50, worst: 60 } };

    return report;
  };

  test('nothing, the GPU, the main thread, something else', () => {
    expect(limit(smooth())).toBe('none');

    const gpu = slow();

    gpu.gpu = { frames: 100, ms: 38, parts: [] };
    expect(limit(gpu)).toBe('gpu');

    const cpu = slow();

    cpu.frames.cpuMs = { mean: 30, median: 30, p95: 35, worst: 40 };
    expect(limit(cpu)).toBe('main-thread');
    // Slow, with the GPU and the engine idle: the page, the browser or the machine
    expect(limit(slow())).toBe('other');
  });

  test('the network, once the frames are fine', () => {
    const report = smooth();

    report.requests.hosts = [
      {
        host: 'tiles.example',
        requests: 30,
        bytes: 0,
        failed: 0,
        ms: { mean: 2800, median: 2500, p95: 4000, worst: 5000 },
        wms: false,
      },
    ];
    expect(limit(report)).toBe('network');
  });
});

describe('a report recorded', () => {
  /** A map drawing a frame every 16 ms, 2 ms of engine each, its GPU timing turned on for the last third */
  const host = (still: boolean): ReportHost & { timing: boolean[] } => {
    const timing: boolean[] = [];
    let on = false;

    return {
      timing,
      renderer: 'webgpu',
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
    expect(json.renderer).toBe('webgpu');
  });
});
