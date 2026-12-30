/**
 * The performance report of a map (`GeoMap.report`): what it records for a few seconds (its frames, their GPU time by
 * part, the main thread's long tasks, the requests of the page and its workers) and its layers as they are at the end.
 * The report module, fetched with the first one, reads the recording (`isard_map::report`: the causes of slowness, each
 * with what to do about it), the layers named by their place in the recording; here they get their handles back.
 */

import { RasterLayer } from '../generated/cartography/raster.ts';
import { SymbolLayer } from '../generated/cartography/symbols.ts';
import { VectorLayer } from '../generated/cartography/vectors.ts';
import { ExtrusionLayer } from '../generated/city/extrusions.ts';
import { ModelLayer } from '../generated/city/models.ts';
import { Tiles3dLayer } from '../generated/city/tiles3d.ts';
import { VolumeLayer } from '../generated/city/volumes.ts';
import { CircleLayer, FillLayer, LineLayer } from '../generated/data/features.ts';
import { ShaderLayer } from '../generated/layers/shader.ts';
import { PointCloudLayer } from '../generated/lidar/pointclouds.ts';
import { NetworkLayer } from '../generated/networks/network.ts';
import { GroundLayer } from '../generated/relief/ground.ts';
import { analyseRecording, initSync } from '../generated/wasm/isard_report.js';
import type { RasterLayerStats } from '../generated/wasm/isard_webgpu.js';
import { FlowLayer } from '../generated/weather/flow.ts';
import { StreetWindLayer } from '../generated/weather/street-wind.ts';
import { CustomLayer } from '../layers/custom.ts';
import type { Layer } from '../layers/layers.ts';
import type { MapGpuTimings, MapMemory, MapReport, MapReportCause, MapReportLayer } from '../types.ts';
import { loadedOnce } from '../util/compile.ts';
import { recordRequests } from '../util/request-timing.ts';
import type { DrawnFrame } from './frame-loop.ts';

/** What the report needs of its map */
export interface ReportHost {
  layers: readonly Layer[];
  /** Tells of each frame drawn until the end returned */
  watch(watcher: (frame: DrawnFrame) => void): () => void;
  /** Whether the GPU times the frames' parts, and turning it on or off (false where it cannot) */
  gpuTiming(): boolean;
  setGpuTiming(on: boolean): boolean;
  gpuTimings(): MapGpuTimings | undefined;
  rasterStats(): RasterLayerStats[];
  memory(): MapMemory;
  /** What reads a recording, JSON in and out (`isard_map::report`): asked for once the recording is over, so that its
   * module's download is not among the requests recorded */
  reader(): Promise<(recording: string) => string>;
}

/** Seconds recorded by default */
const SECONDS = 5;

/** What the module reads in a recording (`isard_map::report::Analysis`): the report's numbers, a layer named by its
 * place in the recording */
interface Analysis extends Pick<MapReport, 'frames' | 'longTasks' | 'requests' | 'limit'> {
  gpu?: { frames: number; ms: number; parts: ByPlace<MapGpuTimings['parts'][number]>[] };
  /** One a layer recorded, in their order */
  layers: { gpuMs?: number }[];
  causes: ByPlace<MapReportCause>[];
}

type ByPlace<T> = Omit<T, 'layer'> & { layer?: number };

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
    [FlowLayer, 'flow'],
    [StreetWindLayer, 'street wind'],
    [ShaderLayer, 'shader'],
    [CustomLayer, 'custom'],
  ];

  return kinds.find(([kind]) => layer instanceof kind)?.[1] ?? 'layer';
};

const reportModule = loadedOnce('the report module', (module) => initSync({ module }));

/** The report module ready, fetched from `url` with the first report: its reading of a recording */
export const reportReader = async (url: string | URL): Promise<(recording: string) => string> => {
  await reportModule(url);

  return analyseRecording;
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
  const memory = host.memory();
  const rasters = host.rasterStats();
  const layers: MapReportLayer[] = host.layers
    .filter((layer) => layer.id >= 0)
    .map((layer) => {
      const bytes = memory.layers.find((l) => l.layer === layer)?.bytes;
      const stats =
        layer instanceof Tiles3dLayer || layer instanceof PointCloudLayer || layer instanceof NetworkLayer
          ? layer.stats()
          : rasters.find((s) => s.id === layer.id);

      return { layer, kind: kindOf(layer), ...(bytes !== undefined && { bytes }), ...(stats && { stats }) };
    });
  // A layer's place among them names it in the recording: an id changes when its layer is removed. The layers reported
  // first, then those timed that are not among them (removed or added meanwhile, working for another)
  const timedLayers = [...timed.values()].flatMap(({ parts }) => parts.flatMap(({ layer }) => layer ?? []));
  const handles = [...new Set([...layers.map(({ layer }) => layer), ...timedLayers])];
  const places = new Map(handles.map((layer, place) => [layer, place]));
  const analyse = await host.reader();
  const { gpu, causes, ...analysis }: Analysis = JSON.parse(
    analyse(
      JSON.stringify({
        frames,
        gpu: [...timed.values()].map(({ parts }) => ({
          parts: parts.map(({ part, layer, ms }) => ({ part, layer: layer && places.get(layer), ms })),
        })),
        longTasks: longObserver && longTasks,
        requests: requests.map((r) => ({ ...r, host: URL.canParse(r.url) ? new URL(r.url).host : r.url })),
        layers: layers.map(({ layer, kind, stats }) => ({
          id: layer.id,
          kind,
          tilesDrawn: kind === '3d tiles' && stats && 'tiles' in stats ? stats.drawn : undefined,
          tilesWaiting: stats && 'standIns' in stats ? stats.inFlight : undefined,
        })),
        memory: { budget: memory.budget, held: memory.held },
      }),
    ),
  );
  /** A part or a cause with its layer's handle for its place */
  const withHandle = <T extends { layer?: number }>({ layer: place, ...rest }: T) => {
    const layer = place === undefined ? undefined : handles[place];

    return { ...rest, ...(layer && { layer }) };
  };
  const report = {
    seconds,
    ...analysis,
    ...(gpu && { gpu: { ...gpu, parts: gpu.parts.map(withHandle) } }),
    layers: layers.map((layer, i) => {
      const gpuMs = analysis.layers[i]?.gpuMs;

      return { ...layer, ...(gpuMs !== undefined && { gpuMs }) };
    }),
    memory: { budget: memory.budget, held: memory.held },
    causes: causes.map(withHandle),
  };
  // Its layers by id and kind in JSON: the handles hold their map
  const layerJson = (layer: Layer | undefined) => layer && { id: layer.id, kind: kindOf(layer) };

  return {
    ...report,
    toJSON: () => ({
      ...report,
      ...(report.gpu && {
        gpu: { ...report.gpu, parts: report.gpu.parts.map((p) => ({ ...p, layer: layerJson(p.layer) })) },
      }),
      layers: report.layers.map((l) => ({ ...l, layer: layerJson(l.layer) })),
      causes: report.causes.map((c) => ({ ...c, layer: layerJson(c.layer) })),
    }),
  };
};
