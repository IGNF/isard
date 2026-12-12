/**
 * The hand-written part of the raster layer, whose class is generated from its Rust declaration
 * (`isard_layers::xyz::api`, `raster.api.ts`): where its tiles come from (a URL's template, the application's loader, a
 * PMTiles or MBTiles file, a COG or another grid reprojected: the grids and COGs move to Rust with slice 13), the
 * map's time it follows (`{time}`), its tiles as another raster's mask reads them and a vector basemap's tiles drawn
 * again (both until slice 15); and the converters sending its settings to the engine.
 */

import type { Geometry, Position } from '../data/features.ts';
import { Layer } from '../layers/layers.ts';
import { stepAtOrBefore } from '../map/module.api.ts';
import type { GeoMap } from '../map.ts';
import type { RasterStyle, RasterTime } from '../types.api.ts';
import type { RasterMask } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { tileBytes } from './archives.ts';
import { cogRasterLoader, isCog } from './cogloader.ts';
import {
  type CapDraw,
  equirectangularGrid,
  gridCaps,
  gridLoader,
  gridZooms,
  type RemoteReprojection,
  resolveGrid,
} from './grid.ts';
import type { RasterOptions } from './raster.api.ts';
import { ancestorTiles, isDataMask, maskedTiles, maskTiles, type TileDraw, urlTiles } from './raster-mask.ts';

/** Where a raster's tiles come from: the loader drawing them (none: the engine fetches the URL's template), its polar
 * caps' when its grid reaches past Web Mercator's tiles, its zooms in Web Mercator levels */
interface RasterSource {
  loader: TileDraw | undefined;
  caps?: CapDraw | undefined;
  minZoom: number;
  maxZoom: number;
}

/** The tiles of a `pmtiles://` archive or an `mbtiles://` file, drawn at `size`; undefined for another URL */
const archiveLoader = (url: string, size: number): TileDraw | undefined => {
  if (!url.startsWith('pmtiles://') && !url.startsWith('mbtiles://')) return undefined;

  return async (z, x, y, signal) => {
    const bytes = await tileBytes(`${url}/${z}/${x}/${y}`, 'auto', signal);

    return bytes ? createImageBitmap(new Blob([bytes]), { resizeWidth: size, resizeHeight: size }) : null;
  };
};

/** Where the tiles of a raster at `url` come from; `remote` reprojects in the workers */
const sourceOf = (options: RasterOptions, url: string, remote: RemoteReprojection): RasterSource => {
  const { grid = 'mercator', size = 256, minZoom = 0, maxZoom = 19 } = options;
  const cog = !options.loader && isCog(url);

  // A Cloud-Optimized GeoTIFF: its tiles read by range requests, reprojected from its grid
  if (cog) return { loader: cogRasterLoader(url, options, size, remote), minZoom, maxZoom };

  const loader = options.loader ?? archiveLoader(url, size);

  if (grid === 'mercator' || loader) return { loader, minZoom, maxZoom };
  if (grid === 'equirectangular') {
    // `minZoom` and `maxZoom` are levels of the source: its level n has the pixel size of Mercator level n + 1 at the
    // equator
    const resolved = resolveGrid(equirectangularGrid(minZoom, maxZoom));

    return {
      loader: gridLoader(url, resolved, size, remote),
      caps: gridCaps(url, resolved, remote),
      minZoom: minZoom + 1,
      maxZoom: maxZoom + 1,
    };
  }

  const resolved = resolveGrid(grid);
  const zooms = gridZooms(resolved);

  return {
    loader: gridLoader(url, resolved, size, remote),
    caps: gridCaps(url, resolved, remote),
    minZoom: options.minZoom ?? zooms.minZoom,
    maxZoom: options.maxZoom ?? zooms.maxZoom,
  };
};

/** The raster layer's base: its source at the time shown, its settings read from the generated class */
export abstract class RasterLayerBase extends Layer {
  /** The time it shows, as `{time}` takes it (undefined: it does not follow the map's time) */
  #shown: string | undefined;
  /** What its tiles are drawn for besides their URL (a vector basemap's style zoom): another loads them again */
  #drawnFor = '';
  /** Whether its mask is data on the map, cutting its tiles as they load (a change of it loads them again) */
  #dataMasked: boolean;
  /** Its source, for the URL it was made for */
  #source: { url: string; source: RasterSource } | undefined;
  readonly #remote: RemoteReprojection;

  /** @internal */
  constructor(
    map: GeoMap,
    private readonly options: RasterOptions,
  ) {
    super(map);
    this.#remote = map.remoteReprojection;
    this.#dataMasked = isDataMask(options.mask);
    if (options.time) this.whenRemoved.push(map.clock.watch(() => this.timeChanged()));
  }

  abstract getStyle(): RasterStyle;

  abstract getMask(): RasterMask | undefined;

  /** @internal Its tiles loaded again for `key` (a vector basemap's style zoom), those shown kept until replaced */
  redraw(key: string): void {
    if (key === this.#drawnFor) return;
    this.#drawnFor = key;
    this.sendSource();
  }

  /** @internal The image of its tile `z`/`x`/`y` as it is served, without its mask (another raster's mask): past its
   * deepest level, its ancestor's part */
  tileImage(z: number, x: number, y: number, signal: AbortSignal): Promise<ImageBitmap | null> {
    const url = this.url();
    const { loader, maxZoom } = this.source(url);

    return ancestorTiles(loader ?? urlTiles(url), maxZoom)(z, x, y, signal);
  }

  /** @internal Its mask changed (`setMask`): a mask of data on the map, before or now, cuts its tiles as they load */
  protected maskChanged(mask: RasterMask | undefined): void {
    const reload = this.#dataMasked || isDataMask(mask);

    this.#dataMasked = isDataMask(mask);
    if (reload) this.sendSource();
  }

  /** @internal What the engine's `addRaster` takes, at the time shown */
  protected engineValues() {
    const { opacity, saturation } = this.getStyle();
    const { size, ground = true, blankTiles } = this.options;

    this.#shown = this.timeKey();

    const url = this.url();
    const { minZoom, maxZoom, caps } = this.source(url);
    // Three numbers each: byte length, then the high and low words of the FNV-1a 64
    const blank = blankTiles?.flatMap(({ bytes, fnv1a }) => {
      const hash = BigInt(`0x${fnv1a}`);

      return [bytes, Number(hash >> 32n), Number(hash & 0xffffffffn)];
    });

    return {
      url: this.engineUrl(url),
      minZ: minZoom,
      maxZ: maxZoom,
      opacity,
      saturation,
      size,
      loader: this.drawn(url),
      ground,
      caps,
      blank: blank && Uint32Array.from(blank),
    };
  }

  /** `{time}` at the map's time */
  private timeKey(): string | undefined {
    const { time } = this.options;

    return time && formatTime(time, this.map.clock.time);
  }

  /** The map's time changed: the tiles of the time it falls on, if another */
  private timeChanged(): void {
    const key = this.timeKey();

    if (key === this.#shown) return;
    this.#shown = key;
    this.sendSource();
  }

  /** Its source sent again to the engine (another time, a mask of data, drawn for another key): the tiles shown kept
   * until replaced */
  private sendSource(): void {
    if (this.id < 0) return;

    const url = this.url();

    this.map.engine.setRasterSource(this.id, this.engineUrl(url), this.drawn(url), this.source(url).caps);
    this.map.requestRender();
  }

  /** The URL of the tiles at the time shown */
  private url(): string {
    const key = this.#shown;

    return key === undefined ? this.options.url : this.options.url.replaceAll(/\{time\}|%7Btime%7D/gi, key);
  }

  /** The URL the engine knows its tiles by: their URL, and what they are drawn for */
  private engineUrl(url: string): string {
    return this.#drawnFor ? `${url}#${this.#drawnFor}` : url;
  }

  /** The source of the tiles at `url`, made once per URL */
  private source(url: string): RasterSource {
    if (this.#source?.url !== url) this.#source = { url, source: sourceOf(this.options, url, this.#remote) };

    return this.#source.source;
  }

  /** What draws its tiles at `url` (none: the engine fetches them), within its mask when the mask is data on the map */
  private drawn(url: string): TileDraw | undefined {
    const { loader } = this.source(url);
    const mask = this.getMask();
    const { size = 256 } = this.options;

    if (!isDataMask(mask)) return loader;

    return maskedTiles(loader ?? urlTiles(url), maskTiles(mask, size), mask.outside ?? false, size);
  }
}

/** The day of a time in UTC, `YYYY-MM-DD` */
const isoDay = (time: Date): string => time.toISOString().slice(0, 10);

/** A raster's times sorted, as the map module reads a series of steps: once per `RasterTime` object (its `times` are
 * not changed in place: `RasterTime.times`) */
const sortedTimes = new WeakMap<RasterTime, Float64Array>();

/** @internal `{time}` of a raster of a series at time `now` (ms): the latest of its times at or before it (the first,
 * before them all), formatted */
export const formatTime = (time: RasterTime, now: number): string => {
  const { times, format = isoDay } = time;
  const sorted = sortedTimes.get(time) ?? Float64Array.from(times ?? [], Number).sort();

  sortedTimes.set(time, sorted);
  return format(new Date(sorted[stepAtOrBefore(sorted, now)] ?? now));
};

/** @internal A raster layer's style sent to the engine */
export const sendStyle = (engine: Engine, id: number, { opacity, saturation }: RasterStyle): void => {
  engine.setRasterStyle(id, opacity, saturation);
};

/** The polygons of a geometry (each its rings: its outline, then its holes), wherever they stand in it */
const polygonsOf = (geometry: Geometry | null): Position[][][] => {
  switch (geometry?.type) {
    case 'Polygon':
      return [geometry.coordinates];
    case 'MultiPolygon':
      return geometry.coordinates;
    case 'GeometryCollection':
      return geometry.geometries.flatMap(polygonsOf);
    default:
      return [];
  }
};

/** A mask of GeoJSON polygons */
type PolygonMask = Extract<RasterMask, { polygons: unknown }>;

/** The geometries of a mask's polygons, whichever way they are given */
const geometriesOf = (polygons: PolygonMask['polygons']): (Geometry | null)[] => {
  if (Array.isArray(polygons)) return polygons.map((f) => f.geometry);
  if (polygons.type === 'FeatureCollection') return polygons.features.map((f) => f.geometry);
  if (polygons.type === 'Feature') return [polygons.geometry];

  return [polygons];
};

/** @internal The rings of a mask's polygons: their points in pairs, the points of each ring, the rings of each
 * polygon */
export const maskRings = ({
  polygons,
}: PolygonMask): { coordinates: Float64Array; lengths: Uint32Array; rings: Uint32Array } => {
  const all = geometriesOf(polygons).flatMap(polygonsOf);
  const rings = all.flat();

  return {
    // Longitude and latitude, a third coordinate left out
    coordinates: Float64Array.from(rings.flatMap((ring) => ring.flatMap((p) => p.slice(0, 2)))),
    lengths: Uint32Array.from(rings.map((ring) => ring.length)),
    rings: Uint32Array.from(all.map((polygon) => polygon.length)),
  };
};

/** @internal Sends a mask of GeoJSON polygons to the engine, which cuts the tiles' slots; none for another mask (the
 * tiles cut as they load, `RasterLayerBase.maskChanged`) */
export const sendMask = (engine: Engine, id: number, mask: RasterMask | undefined): void => {
  const polygons = mask && 'polygons' in mask ? mask : undefined;
  const { coordinates, lengths, rings } = polygons
    ? maskRings(polygons)
    : { coordinates: new Float64Array(), lengths: new Uint32Array(), rings: new Uint32Array() };

  engine.setRasterMask(id, coordinates, lengths, rings, polygons?.outside ?? false);
};
