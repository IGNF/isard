/**
 * The performance report of a map (`GeoMap.report`): what it records for a few seconds (its frames, their GPU time by
 * part, the main thread's long tasks, the requests of the page and its workers), its layers as they are at the end,
 * and the causes of slowness read from them, each with what to do about it.
 */

import { RasterLayer } from '../cartography/raster.ts';
import { SymbolLayer } from '../cartography/symbols.ts';
import { VectorLayer } from '../cartography/vectors.ts';
import { ExtrusionLayer } from '../city/extrusions.ts';
import { ModelLayer } from '../city/models.ts';
import { Tiles3dLayer } from '../city/tiles3d.ts';
import { VolumeLayer } from '../city/volumes.ts';
import { CircleLayer, FillLayer, LineLayer } from '../data/features.api.ts';
import type { Layer } from '../layers/layers.ts';
import { PointCloudLayer } from '../lidar/pointclouds.ts';
import { NetworkLayer } from '../networks/network.ts';
import { GroundLayer } from '../relief/ground.ts';
import type {
  MapGpuTimings,
  MapMemory,
  MapReport,
  MapReportCause,
  MapReportHost,
  MapReportLayer,
  MapReportLimit,
  MapReportSpread,
} from '../types.ts';
import { recordRequests, type TimedRequest } from '../util/request-timing.ts';
import type { RasterLayerStats } from '../wasm/isard_webgpu.js';
import type { DrawnFrame } from './frame-loop.ts';

/** What the report needs of its map */
export interface ReportHost {
  renderer: 'webgpu' | 'webgl2';
  layers: readonly Layer[];
  /** Tells of each frame drawn until the end returned */
  watch(watcher: (frame: DrawnFrame) => void): () => void;
  /** Whether the GPU times the frames' parts, and turning it on or off (false where it cannot) */
  gpuTiming(): boolean;
  setGpuTiming(on: boolean): boolean;
  gpuTimings(): MapGpuTimings | undefined;
  rasterStats(): RasterLayerStats[];
  memory(): MapMemory;
}

/** Seconds recorded by default */
const SECONDS = 5;
/** Frames further apart than this (ms) were not drawn one after the other: the map stood still between them */
const RUN_GAP_MS = 100;
/** Frames slower than this on average (ms, under 40 a second) are slow */
const SLOW_FRAME_MS = 25;
/** Frames slower than this on average (ms, under 55 a second) miss the display's: what takes them holds the map back */
const DISPLAY_FRAME_MS = 18;
/** The engine's work on the main thread a frame past which the frames wait on the CPU (ms) */
const CPU_FRAME_MS = 12;
/** A server slower than this at its median (ms) */
const SLOW_SERVER_MS = 1000;
/** Requests heavier than this at their median (bytes) */
const HEAVY_BYTES = 2 ** 20;
/** 3D Tiles drawn at once past which the dataset lacks coarse levels */
const MANY_TILES = 400;

/** Items grouped by a key, in the order met */
const groupBy = <T>(items: readonly T[], key: (item: T) => string): Map<string, T[]> =>
  items.reduce((groups, item) => {
    const k = key(item);
    const group = groups.get(k);

    if (group) group.push(item);
    else groups.set(k, [item]);

    return groups;
  }, new Map<string, T[]>());

/** Milliseconds to the hundredth */
const round = (ms: number): number => Math.round(ms * 100) / 100;

const spread = (values: readonly number[]): MapReportSpread => {
  const sorted = [...values].sort((a, b) => a - b);
  const at = (q: number) => round(sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] ?? 0);

  return {
    mean: round(sorted.reduce((sum, v) => sum + v, 0) / Math.max(1, sorted.length)),
    median: at(0.5),
    p95: at(0.95),
    worst: round(sorted.at(-1) ?? 0),
  };
};

/** A layer's kind, as the report names it */
const kindOf = (layer: Layer): string => {
  const kinds: [new (...args: never[]) => Layer, string][] = [
    [Tiles3dLayer, '3d tiles'],
    [PointCloudLayer, 'point cloud'],
    [RasterLayer, 'raster'],
    [VectorLayer, 'vector tiles'],
    [ExtrusionLayer, 'extrusions'],
    [FillLayer, 'fills'],
    [VolumeLayer, 'volumes'],
    [LineLayer, 'lines'],
    [CircleLayer, 'circles'],
    [SymbolLayer, 'symbols'],
    [ModelLayer, 'models'],
    [NetworkLayer, 'network'],
    [GroundLayer, 'ground'],
  ];

  return kinds.find(([kind]) => layer instanceof kind)?.[1] ?? 'layer';
};

/** WMS `GetMap`: a raster drawn by the server for each tile */
const isWms = (url: string): boolean => /[?&](service=wms|request=getmap)\b/i.test(url);

const hostsOf = (requests: readonly TimedRequest[]): MapReportHost[] => {
  const byHost = groupBy(requests, (r) => (URL.canParse(r.url) ? new URL(r.url).host : r.url));

  return [...byHost]
    .map(([host, list]) => ({
      host,
      requests: list.length,
      bytes: list.reduce((sum, r) => sum + r.bytes, 0),
      failed: list.filter((r) => r.status >= 400).length,
      ms: spread(list.map((r) => r.ms)),
      wms: list.some((r) => isWms(r.url)),
    }))
    .sort((a, b) => b.requests - a.requests);
};

/** What to do about a layer costly on the GPU, by its kind */
const gpuRemedy = (kind: string): string =>
  ({
    '3d tiles': 'raise its maxScreenSpaceError (coarser tiles), or keep it to a smaller area',
    'point cloud': 'lower its pointBudget or its point size, or raise its maxScreenSpaceError',
    raster: 'stack fewer raster layers, or drape one composed image',
    'vector tiles': 'draw fewer of its layers at this zoom (minzoom), or simpler geometries',
    extrusions: 'draw fewer or simpler buildings at this zoom, or turn their shadows off',
    models: 'use lighter models (fewer triangles, smaller textures), or fewer instances',
  })[kind] ?? 'draw it at fewer zooms, or simplify what it draws';

const ms1 = (ms: number) => `${ms.toFixed(1)} ms`;

/** What holds the map back, from its causes and its numbers */
export const limitOf = (
  report: Omit<MapReport, 'causes' | 'limit' | 'toJSON'>,
  causes: readonly MapReportCause[],
): MapReportLimit => {
  const { frames, gpu, longTasks, requests } = report;
  const found = (code: MapReportCause['code']) => causes.some((c) => c.code === code);
  const budget = `a frame every ${ms1(frames.interval.mean)}`;

  if (found('gpu-bound')) {
    return { by: 'gpu', message: `the GPU: ${ms1(gpu?.ms ?? 0)} of work for ${budget}` };
  }
  if (found('cpu-bound') || found('long-tasks')) {
    const held = longTasks && longTasks.ms > 0 ? `, the thread held ${ms1(longTasks.ms)} by long tasks` : '';

    return { by: 'main-thread', message: `the main thread: the engine ${ms1(frames.cpuMs.median)} a frame${held}` };
  }
  if (found('slow-frames')) {
    return {
      by: 'other',
      message: `neither the GPU (${gpu ? ms1(gpu.ms) : 'not measured'}) nor the engine (${ms1(frames.cpuMs.median)}) for ${budget}: the page's work between frames, the browser slowing the tab, or the machine busy elsewhere`,
    };
  }

  const slowest = requests.hosts.find((h) => h.requests >= 5 && h.ms.median > SLOW_SERVER_MS);

  if (slowest || found('rasters-waiting') || found('failed-requests')) {
    return {
      by: 'network',
      message: slowest
        ? `the network: the frames are fine, ${slowest.host} answers in ${ms1(slowest.ms.median)}`
        : 'the network: the frames are fine, tiles wait on their servers',
    };
  }

  return {
    by: 'none',
    message: frames.fps > 0 ? `nothing: ${frames.fps} frames a second` : 'nothing: the map stood still',
  };
};

/** The causes of slowness in a report */
export const causesOf = (report: Omit<MapReport, 'causes' | 'limit' | 'toJSON'>): MapReportCause[] => {
  const causes: MapReportCause[] = [];
  const { frames, gpu, longTasks, requests, layers, memory } = report;
  const { mean } = frames.interval;
  const slow = frames.fps > 0 && mean > SLOW_FRAME_MS;
  // Under the display's rate, the frames wait on what takes most of their time: the GPU's or the engine's
  const missing = frames.fps > 0 && mean > DISPLAY_FRAME_MS;
  const gpuBound = missing && gpu !== undefined && gpu.ms > 0.8 * mean;
  const cpuBound = missing && frames.cpuMs.median > CPU_FRAME_MS;
  const bound = slow ? 'high' : 'medium';

  if (slow) {
    causes.push({
      code: 'slow-frames',
      severity: mean > 2 * SLOW_FRAME_MS ? 'high' : 'medium',
      message: `${frames.fps} frames a second (a frame every ${ms1(mean)} on average, ${ms1(frames.interval.p95)} at the 95th percentile)`,
      remedy:
        gpuBound || cpuBound
          ? 'see the causes below; the quality steps down by itself with quality: "auto"'
          : "neither the GPU nor the engine takes the frames: the page's own work between them (listeners, other scripts), or the browser slowing the tab down (in the background, on battery)",
    });
  }
  if (gpuBound) {
    causes.push({
      code: 'gpu-bound',
      severity: bound,
      message: `the GPU takes ${ms1(gpu.ms)} a frame: the frames wait on it`,
      remedy: 'lower the quality (setQuality), or lighten the costliest layers below',
    });
  }
  if (cpuBound) {
    causes.push({
      code: 'cpu-bound',
      severity: bound,
      message: `the engine works ${ms1(frames.cpuMs.median)} a frame on the main thread`,
      remedy:
        'fewer layers or features changed each frame; work done for each frame by the page (listeners of move or render) moved to a shader or a worker',
    });
  }
  if (gpu && gpu.ms > 0) {
    layers
      .filter((l) => l.gpuMs !== undefined && l.gpuMs > 4 && l.gpuMs > 0.4 * gpu.ms)
      .forEach((l) => {
        causes.push({
          code: 'gpu-layer',
          severity: slow ? 'high' : 'low',
          message: `the ${l.kind} layer ${l.layer.id} takes ${ms1(l.gpuMs ?? 0)} of the GPU's ${ms1(gpu.ms)} a frame`,
          remedy: gpuRemedy(l.kind),
          layer: l.layer,
        });
      });
  }
  if (longTasks && (longTasks.ms > 250 || longTasks.worst > 200)) {
    causes.push({
      code: 'long-tasks',
      severity: longTasks.worst > 500 ? 'high' : 'medium',
      message: `the main thread was held ${longTasks.count} times, ${ms1(longTasks.ms)} in all (${ms1(longTasks.worst)} at worst): the map stutters`,
      remedy:
        "decode or compute large data in a worker, cut long work of the page's into pieces; GeoJSON of many features as vector tiles",
    });
  }
  if (frames.still > 30 && frames.still > 0.5 * frames.count) {
    causes.push({
      code: 'still-frames',
      severity: 'medium',
      message: `${frames.still} frames drawn while nothing moved nor loaded: something asks for frames all the time`,
      remedy:
        'call requestRender only when something changed, not in an animation loop; a layer updated every frame only while it changes',
    });
  }
  requests.hosts.forEach((h) => {
    if (h.requests >= 5 && h.ms.median > SLOW_SERVER_MS) {
      causes.push({
        code: 'slow-server',
        severity: h.ms.median > 3 * SLOW_SERVER_MS ? 'high' : 'medium',
        message: `${h.host} answers in ${ms1(h.ms.median)} at its median (${h.requests} requests)`,
        remedy: 'a server closer or cached (a CDN), tiles made in advance rather than on request',
      });
    }
    if (h.wms && h.requests >= 5) {
      causes.push({
        code: 'wms',
        severity: 'medium',
        message: `${h.host} draws WMS images on request`,
        remedy: 'the same layer as WMTS (or XYZ tiles) from the same server: tiles made in advance, cached',
      });
    }
    if (h.failed >= 3) {
      causes.push({
        code: 'failed-requests',
        severity: 'medium',
        message: `${h.failed} of ${h.requests} requests to ${h.host} failed`,
        remedy: 'check the URLs, the access (keys, CORS) and the zooms the server has (maxzoom)',
      });
    }
    if (h.requests >= 5 && h.bytes / h.requests > HEAVY_BYTES) {
      causes.push({
        code: 'heavy-requests',
        severity: 'medium',
        message: `${h.host} sends ${(h.bytes / h.requests / 2 ** 20).toFixed(1)} MB a request`,
        remedy: 'compressed data (Draco or meshopt geometry, KTX2 textures, gzip), smaller tiles',
      });
    }
  });
  layers.forEach((l) => {
    const stats = l.stats;

    if (l.kind === '3d tiles' && stats && 'tiles' in stats && stats.drawn > MANY_TILES) {
      causes.push({
        code: 'many-tiles',
        severity: 'medium',
        message: `the 3D Tiles layer ${l.layer.id} draws ${stats.drawn} tiles at once`,
        remedy:
          'the dataset lacks coarse levels of detail (tiles merged as they get far): build it with them; else raise its maxScreenSpaceError',
        layer: l.layer,
      });
    }
    if (stats && 'standIns' in stats && stats.inFlight > 60) {
      causes.push({
        code: 'rasters-waiting',
        severity: 'low',
        message: `the raster layer ${l.layer.id} waits on ${stats.inFlight} tiles from its server`,
        remedy: 'a faster server, or fewer raster layers loaded at once',
        layer: l.layer,
      });
    }
  });
  if (memory.budget > 0 && memory.held > 0.9 * memory.budget) {
    causes.push({
      code: 'memory-full',
      severity: 'low',
      message: `the layers hold ${(memory.held / 2 ** 20).toFixed(0)} of the ${(memory.budget / 2 ** 20).toFixed(0)} MB of GPU memory allowed: tiles are evicted and fetched again`,
      remedy: 'a larger budget (GeoMapOptions.memory) on a device that has it, or fewer layers',
    });
  }
  if (report.renderer === 'webgl2') {
    causes.push({
      code: 'webgl2',
      severity: 'low',
      message: 'the map draws through WebGL2: this browser or device gave no WebGPU',
      remedy: 'a browser with WebGPU (Chrome, Edge, Safari 26, Firefox 141 on Windows) draws faster',
    });
  }

  const order = { high: 0, medium: 1, low: 2 };

  return causes.sort((a, b) => order[a.severity] - order[b.severity]);
};

/** Records `seconds` of the map, then reads its layers: its report */
export const record = async (host: ReportHost, seconds = SECONDS): Promise<MapReport> => {
  const frames: DrawnFrame[] = [];
  // The GPU times the last third only: a frame timed draws each part in a pass of its own, slower
  const timed = new Map<number, MapGpuTimings>();
  let timing = false;
  const wasTiming = host.gpuTiming();
  const unwatch = host.watch((frame) => {
    frames.push(frame);
    if (!timing) return;

    const gpu = host.gpuTimings();

    if (gpu) timed.set(gpu.frame, gpu);
  });
  const longTasks: number[] = [];
  const longObserver =
    typeof PerformanceObserver !== 'undefined' && PerformanceObserver.supportedEntryTypes.includes('longtask')
      ? new PerformanceObserver((list) => longTasks.push(...list.getEntries().map((e) => e.duration)))
      : undefined;
  const stopRequests = recordRequests();

  longObserver?.observe({ type: 'longtask' });
  try {
    await new Promise((r) => setTimeout(r, (seconds * 2000) / 3));
    timing = host.setGpuTiming(true);
    await new Promise((r) => setTimeout(r, (seconds * 1000) / 3));
  } finally {
    unwatch();
    longObserver?.disconnect();
    if (!wasTiming) host.setGpuTiming(false);
  }

  const requests = stopRequests();
  // The intervals of frames drawn one after the other
  const intervals = frames
    .slice(1)
    .map((f, i) => f.now - (frames[i]?.now ?? f.now))
    .filter((dt) => dt > 0 && dt < RUN_GAP_MS);
  const interval = spread(intervals);
  // The GPU's parts: their mean a frame timed (frames without the part count 0)
  const gpuFrames = [...timed.values()];
  const partKey = (p: MapGpuTimings['parts'][number]) => `${p.part}|${p.layer?.id ?? -1}`;
  const parts: MapGpuTimings['parts'] = [
    ...groupBy(
      gpuFrames.flatMap((f) => f.parts),
      partKey,
    ).values(),
  ].flatMap(([first, ...rest]) =>
    first ? [{ ...first, ms: round([first, ...rest].reduce((s, p) => s + p.ms, 0) / gpuFrames.length) }] : [],
  );
  const gpu =
    gpuFrames.length > 0
      ? {
          frames: gpuFrames.length,
          ms: round(parts.reduce((s, p) => s + p.ms, 0)),
          parts: parts.sort((a, b) => b.ms - a.ms),
        }
      : undefined;
  const memory = host.memory();
  const rasters = host.rasterStats();
  const layers: MapReportLayer[] = host.layers
    .filter((layer) => layer.id >= 0)
    .map((layer) => {
      const kind = kindOf(layer);
      // A raster layer has no part of its own: drawn in the ground's
      const own = gpu?.parts.filter((p) => p.layer === layer) ?? [];
      const gpuMs = own.length > 0 ? round(own.reduce((s, p) => s + p.ms, 0)) : undefined;
      const bytes = memory.layers.find((l) => l.layer === layer)?.bytes;
      const stats =
        layer instanceof Tiles3dLayer || layer instanceof PointCloudLayer || layer instanceof NetworkLayer
          ? layer.stats()
          : rasters.find((s) => s.id === layer.id);

      return {
        layer,
        kind,
        ...(gpuMs !== undefined && { gpuMs }),
        ...(bytes !== undefined && { bytes }),
        ...(stats && { stats }),
      };
    });
  const report = {
    seconds,
    renderer: host.renderer,
    frames: {
      count: frames.length,
      fps: interval.mean > 0 ? Math.round(1000 / interval.mean) : 0,
      interval,
      cpuMs: spread(frames.map((f) => f.ms)),
      still: frames.filter((f) => f.still).length,
    },
    ...(gpu && { gpu }),
    ...(longObserver && {
      longTasks: {
        count: longTasks.length,
        ms: round(longTasks.reduce((s, d) => s + d, 0)),
        worst: Math.max(0, ...longTasks),
      },
    }),
    requests: {
      count: requests.length,
      bytes: requests.reduce((s, r) => s + r.bytes, 0),
      failed: requests.filter((r) => r.status >= 400).length,
      hosts: hostsOf(requests),
    },
    layers,
    memory: { budget: memory.budget, held: memory.held },
  };
  const causes = causesOf(report);
  const limit = limitOf(report, causes);
  // Its layers by id and kind in JSON: the handles hold their map
  const layerJson = (layer: Layer | undefined) => layer && { id: layer.id, kind: kindOf(layer) };

  return {
    ...report,
    limit,
    causes,
    toJSON: () => ({
      ...report,
      limit,
      ...(gpu && { gpu: { ...gpu, parts: gpu.parts.map((p) => ({ ...p, layer: layerJson(p.layer) })) } }),
      layers: layers.map((l) => ({ ...l, layer: layerJson(l.layer) })),
      causes: causes.map((c) => ({ ...c, layer: layerJson(c.layer) })),
    }),
  };
};
