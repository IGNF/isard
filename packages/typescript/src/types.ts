/** Public types of the `isard` package still written by hand: those that name a layer's handle (`Layer`), a raster's
 * mask and drape, the map's report. The others are declared in Rust (`types.api.ts`), named again here for the SDK's
 * own modules */

import type { RasterLayer } from './cartography/raster.api.ts';
import type { VectorTiles } from './cartography/vectortiles.ts';
import type { GeometryKind } from './data/columns.ts';
import type { Feature, FeatureData, Geometry } from './data/features.ts';
import type { FeatureFileRead, FeatureFileSource } from './data/files.ts';
import type { Layer } from './layers/layers.ts';
import type { Clock } from './map/clock.ts';
import type { QualitySettings } from './map/quality.ts';
import type { Json } from './style/vectorstyle.ts';
import type { PngEncoding } from './types.api.ts';
import type { Engine, NetworkStats, PointCloudStats, RasterLayerStats, Tiles3dStats } from './wasm/isard_webgpu.js';

export type { LonLat } from './geodesy/lon-lat.ts';
export type {
  AnimationOptions,
  AtmosphereOptions,
  Basemap,
  BasemapName,
  BodyOptions,
  CelestialBody,
  ClipBox,
  ClipCylinder,
  ClipPolygon,
  ClipVolume,
  ClipVolumeBase,
  ClockOptions,
  Collisions,
  ConicProjection,
  FeatureColor,
  FeatureTime,
  FirstPersonView,
  FitBoundsOptions,
  FitBox,
  FlyToOptions,
  FollowOptions,
  GeoMapOptions,
  Gestures,
  LoadingMode,
  MapEvents,
  MapHoverFeatureEvent,
  MapPointerEvent,
  PhotoOptions,
  PngEncoding,
  Point,
  PolarProjection,
  Projection,
  Quality,
  RasterGrid,
  SunOptions,
  TerrainEncoding,
  TerrainFormat,
  TerrainMode,
  TerrainModel,
  TerrainOptions,
  TerrainSource,
  TransverseProjection,
  ViewshedOptions,
} from './types.api.ts';

/** An object of options with every one of them given (a getter's answer, the defaults filled in) */
export type Filled<T> = { [K in keyof T]-?: Exclude<T[K], undefined> };

/** Layers shown on one side of a vertical line only (`GeoMap.setSwipe`) */
export interface SwipeOptions {
  /** CSS pixels from the left of the map */
  position: number;
  layers: readonly Layer[];
  /** The side they show on (default 'left') */
  side?: 'left' | 'right';
  /** Layers shown on the other side only: two meshes of the same place, each on its side, never drawn over each other */
  other?: readonly Layer[];
}

/** The GPU memory of a map's layers (`GeoMap.memory`), bytes */
export interface MapMemory {
  /** What they may hold (`GeoMapOptions.memory`) */
  budget: number;
  /** What they hold: the tiles of the 3D Tiles, point clouds and vector tiles, the pools of the rasters' tiles (the
   * relief's included), each one's full from its creation */
  held: number;
  /** Each layer's, bottom first */
  layers: { layer: Layer; bytes: number }[];
}

/** Where a new layer goes: under `before`, or on top of the others (under the labels kept on top) */
export interface Placement {
  before?: Layer;
}

/**
 * Where a raster layer shows (`RasterOptions.mask`): within polygons, or outside them with `outside` (a nautical chart
 * at sea, the polygons the land). GeoJSON polygons (`polygons`), cut by the engine in each tile as it arrives; the
 * polygons of a vector tiles' source layer (`vectorTiles`, `layer`, a MapLibre `filter`: a coastline, a municipality),
 * drawn for each tile by their workers; another raster layer's tiles (`raster`: their alpha, or their altitudes), read
 * by the engine where the ground draws the layer. With polygons and vector tiles, the tiles the mask leaves wholly out
 * are not fetched
 */
export type RasterMask =
  | {
      /** Polygons in longitudes and latitudes, their holes left out, those that overlap joined: a geometry or
       * features, other geometries ignored */
      polygons: Geometry | FeatureData;
      outside?: boolean;
    }
  | {
      vectorTiles: VectorTiles;
      /** The source layer of its polygons (`water`, `landuse`…) */
      layer: string;
      /** A MapLibre filter of its features (`['==', ['get', 'class'], 'ocean']`) */
      filter?: Json;
      outside?: boolean;
    }
  | {
      /** Another raster layer of the map: shown where its tiles are opaque; or, with `range`, by its altitudes. Read
       * where the ground draws the masked layer (not where it is draped on a 3D layer), at the other layer's own
       * levels, its own mask counted; nothing is shown where the other layer has no tile loaded */
      raster: RasterLayer;
      /** Shown where the other raster's altitudes lie in this range (metres, inclusive): its tiles a relief's PNG in
       * `encoding` (land and sea from an elevation: `[0, 9000]`) */
      range?: [min: number, max: number];
      /** The other raster's encoding of its altitudes (default 'terrarium') */
      encoding?: PngEncoding;
      outside?: boolean;
    };

/** A raster layer draped on a 3D layer's faces (3D Tiles, extrusions, a vector tiles layer's buildings, models), as
 * Cesium's imagery on 3D Tiles: each point of a face takes the raster's color where it stands (its longitude and
 * latitude, whatever its height) */
export interface Drape {
  /** The raster layer, on the same map (with `ground: false`, on the 3D layers only) */
  raster: RasterLayer;
  /** 'up': the faces looking up, the roofs (default); 'all': the walls too, the raster stretched down them */
  faces?: 'up' | 'all';
  /** 0 to 1 (default 1), times the raster layer's opacity */
  opacity?: number;
}

/** The GPU time of a frame (`GeoMap.gpuTimings`), in all and by part (ms) */
export interface MapGpuTimings {
  /** The frame's number */
  frame: number;
  ms: number;
  /** The backdrop (sky, globe), the ground (the raster layers over the relief), each layer (with its handle), the
   * shadows, the panorama, the viewshed */
  parts: {
    part: 'backdrop' | 'ground' | 'layer' | 'shadows' | 'panorama' | 'viewshed' | 'projectors' | 'effects';
    layer?: Layer;
    ms: number;
  }[];
}

/** How long `GeoMap.report` records: `seconds` (default 5), the map moved meanwhile to measure its frames */
export interface MapReportOptions {
  seconds?: number;
}

/** Milliseconds: the mean, the median, the 95th percentile, the worst */
export interface MapReportSpread {
  mean: number;
  median: number;
  p95: number;
  worst: number;
}

/** A server the map fetched from while it recorded: its requests, bytes (0 where it hides them: no
 * `Timing-Allow-Origin`), failures, durations (ms); `wms`: some were WMS `GetMap` */
export interface MapReportHost {
  host: string;
  requests: number;
  bytes: number;
  failed: number;
  ms: MapReportSpread;
  wms: boolean;
}

/** A layer as it was at the end of the report: its kind, its mean GPU time a frame (ms, where measured), the GPU
 * memory it holds (bytes) and its counters (its `stats()`, the raster layers' `GeoMap.stats`) */
export interface MapReportLayer {
  layer: Layer;
  kind: string;
  gpuMs?: number;
  bytes?: number;
  stats?: RasterLayerStats | Tiles3dStats | PointCloudStats | NetworkStats;
}

/** What holds a map back (`MapReport.limit`): `'gpu'`, the frames wait on the GPU; `'main-thread'`, on the engine's
 * work or the page's long tasks; `'network'`, the frames are fine but the data waits on its servers; `'other'`, the
 * frames are slow with neither the GPU nor the main thread busy: the page's own work between frames, the browser
 * slowing the tab down, the machine busy with something else; `'none'`, nothing */
export interface MapReportLimit {
  by: 'gpu' | 'main-thread' | 'network' | 'other' | 'none';
  message: string;
}

/** A cause of slowness the report found: what it is, how bad, what to do about it, and its layer if it has one */
export interface MapReportCause {
  code:
    | 'slow-frames'
    | 'gpu-bound'
    | 'cpu-bound'
    | 'gpu-layer'
    | 'long-tasks'
    | 'still-frames'
    | 'slow-server'
    | 'wms'
    | 'failed-requests'
    | 'heavy-requests'
    | 'many-tiles'
    | 'rasters-waiting'
    | 'memory-full';
  severity: 'high' | 'medium' | 'low';
  message: string;
  remedy: string;
  layer?: Layer;
}

/**
 * Where a map spent its time while `GeoMap.report` recorded: its frames (their intervals while drawn one after the
 * other, the engine's time on the main thread, those drawn while nothing changed), its GPU time by part (WebGPU with
 * `timestamp-query`, the last third of the recording), the main thread's long tasks (Chromium), the requests of the
 * page and its workers by server, its layers, its GPU memory, and the causes found with what to do. `JSON.stringify`
 * gives it whole, its layers by id and kind, for an issue.
 */
export interface MapReport {
  seconds: number;
  frames: {
    count: number;
    /** Frames a second while drawn one after the other (from their mean interval: frames alternating between one and
     * two refreshes count both), 0 if the map stood still */
    fps: number;
    interval: MapReportSpread;
    /** The engine's work on the main thread a frame */
    cpuMs: MapReportSpread;
    /** Frames drawn with the camera still and nothing loading */
    still: number;
  };
  gpu?: {
    frames: number;
    /** The parts' mean a frame: on a GPU drawing by tiles (Apple's), more than the frame */
    ms: number;
    parts: MapGpuTimings['parts'];
  };
  longTasks?: { count: number; ms: number; worst: number };
  requests: { count: number; bytes: number; failed: number; hosts: MapReportHost[] };
  layers: MapReportLayer[];
  memory: { budget: number; held: number };
  /** What holds the map back, in a word and a sentence with its numbers */
  limit: MapReportLimit;
  causes: MapReportCause[];
  toJSON(): unknown;
}

/** What a pick looks at: within `radius` CSS pixels of the point (default 0), among `layers` (default every layer;
 * the others hide nothing) */
export interface PickOptions {
  radius?: number;
  layers?: readonly Layer[];
}

/** A picked feature: its layer handle, its index there (in its tile or node, `node`, for vector tiles and point
 * clouds) and, for line, circle, fill, extrusion, point cloud and 3D
 * Tiles layers, the feature itself (a building of 3D Tiles with its properties); for a custom layer that picks, what
 * its `pick` answers there (`isard/three`: three's nearest `Intersection`) */
export interface FeatureHit {
  layer: Layer;
  index: number;
  node?: number;
  feature: Feature | undefined;
  object?: unknown;
}

/** What a layer handle needs from its map */
export interface LayerHost {
  readonly engine: Engine;
  requestRender(): void;
  /** Forgets a removed layer */
  detach(layer: Layer): void;
  /** Moves a layer under `before`, or on top */
  moveLayer(layer: Layer, before: Layer | undefined): void;
  /** A layer created again in the engine (new id): put at the place of its old id, which is removed */
  replaceLayer(layer: Layer, old: number): void;
  /** Resolves once the map is idle (everything in view loaded and drawn) */
  whenIdle(): Promise<void>;
  /** The map's clock: the time the layers that follow it show */
  readonly clock: Clock;
  /** Whether the map draws in the page's frame `now` (`targetFrameRate`): the layers' own animations step in those only */
  frameDue(now: number): boolean;
  /** Work the map waits on before it is idle (`GeoMap.track`) */
  track<T>(work: Promise<T>): Promise<T>;
  /** What its quality draws (`GeoMap.setQuality`) */
  readonly quality: QualitySettings;
  /** A feature layer's file read off the page (`data/files.ts`) */
  readFeatures(file: FeatureFileSource, kind: GeometryKind): Promise<FeatureFileRead>;
}
