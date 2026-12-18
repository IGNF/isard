/**
 * The hand-written part of the raster layer, whose class is generated from its Rust declaration
 * (`isard_layers::xyz::api`, `raster.api.ts`): where its tiles come from (a URL's template or a PMTiles or MBTiles
 * file, both read by the engine, in Web Mercator or another grid the engine plans, a COG's read with its first tile;
 * the application's loader; a NITF image, planned by the page until slice 13.6), the
 * map's time it follows (`{time}`), its tiles as another raster's mask reads them and a vector basemap's tiles drawn
 * again (both until slice 15); and the converters sending its settings to the engine.
 */

import type { Geometry, Position } from '../data/features.ts';
import { forwardMany, getCrs, inverseMany } from '../geodesy/geodesy.api.ts';
import { Layer } from '../layers/layers.ts';
import { stepAtOrBefore, urlAtTime } from '../map/module.api.ts';
import type { GeoMap } from '../map.ts';
import type { TileMatrixSet } from '../services/services.api.ts';
import type { RasterStyle, RasterTime } from '../types.api.ts';
import type { RasterMask } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { absoluteUrl, cogGrid, isArchiveUrl, isCog } from './archives.ts';
import { gridLoader, gridZooms, type RemoteReprojection, resolveGrid } from './grid.ts';
import type { RasterOptions } from './raster.api.ts';
import { ancestorTiles, isDataMask, maskedTiles, maskTiles, type TileDraw, urlTiles } from './raster-mask.ts';
import { type Mosaic, mosaicTile } from './resample.ts';

/** What gives a raster's tiles to the engine: their images, or for a NITF image's grid their mosaics (the engine draws
 * the tiles from them) */
type EngineDraw = (z: number, x: number, y: number, signal: AbortSignal) => Promise<ImageBitmap | Mosaic | null>;

/** A loader's tiles as images, for the page's own readers of them (a data mask, a raster masking another): a mosaic
 * drawn on the CPU (`mosaicTile`) */
const imageTiles =
  (draw: EngineDraw, size: number): TileDraw =>
  async (z, x, y, signal) => {
    const tile = await draw(z, x, y, signal);

    return tile instanceof ImageBitmap || tile === null ? tile : mosaicTile(tile, size);
  };

/** Where a raster's tiles come from besides its URL: the page's loader giving them (none: the engine fetches the URL's
 * template, planning a grid's tiles itself), its zooms (none: those of the engine's grid) */
interface RasterSource {
  loader: EngineDraw | undefined;
  minZoom: number | undefined;
  maxZoom: number | undefined;
}

/** @internal Where a raster's tiles come from, as the engine takes it (`addRaster`, `setRasterSource`): its URL's
 * template, the time it shows (`{time}`, filled by the engine), what draws its tiles (none: the engine fetches them) */
export interface EngineSource {
  url: string;
  time: string | undefined;
  loader: EngineDraw | undefined;
}

/** Numbers the engine takes for each matrix of a grid (`isard_engine`'s `host::web::PageGrid`): resolution, its
 * height, origin x and y, tile width and height, matrix width and height (infinite: unbounded), limits (NaN: none) */
const GRID_NUMBERS = 12;

/** The page's NITF images, whose tiles are drawn from their blocks in the workers: planned by the page until
 * slice 13.6 */
const isNitf = (url: string): boolean => url.startsWith('nitf://');

/**
 * A raster's grid as the engine takes it (`addRaster`'s `grid`): its matrices in numbers, or the levels of tiles in
 * longitudes and latitudes, and its CRS's conversions of a batch of points in place, the geodesy module's (built in,
 * registered or the application's own), or for a COG what reads them from its file; none in Web Mercator, or where the
 * page plans its tiles (a NITF image)
 */
const engineGrid = (options: RasterOptions) => {
  const { grid = 'mercator' } = options;

  if (isCogSource(options)) return cogGrid(options);
  if (grid === 'mercator' || !enginePlans(options)) return undefined;

  const crs = getCrs(grid === 'equirectangular' ? 'EPSG:4326' : (options.crs ?? grid.crs));
  const conversions = {
    forward: (points: Float64Array) => forwardMany(crs, points),
    inverse: (points: Float64Array) => inverseMany(crs, points),
  };

  if (grid === 'equirectangular') {
    const levels: [number, number] = [options.minZoom ?? 0, options.maxZoom ?? 19];

    return { ids: [], numbers: new Float64Array(), equirectangular: levels, ...conversions };
  }

  return { ...matrixNumbers(grid), ...(grid.bounds ? { bounds: Float64Array.from(grid.bounds) } : {}), ...conversions };
};

/** Whether a raster's tiles are a Cloud-Optimized GeoTIFF's, read by the engine from the file's own grid */
const isCogSource = ({ url, loader }: RasterOptions): boolean => !loader && isCog(url);

/** Whether the engine plans a raster's tiles from another grid (a COG's among them; not a file's, read by the engine in
 * its own grid, nor a NITF image's, planned by the page): the page cannot read them as images for a data mask */
const enginePlans = (options: RasterOptions): boolean => {
  const { grid = 'mercator', url, loader } = options;

  return isCogSource(options) || (grid !== 'mercator' && !loader && !isArchiveUrl(url) && !isNitf(url));
};

/** A tile matrix set's matrices as the engine takes them: their identifiers, `GRID_NUMBERS` numbers each */
const matrixNumbers = ({ matrices }: TileMatrixSet): { ids: string[]; numbers: Float64Array } => {
  const numbers = new Float64Array(matrices.length * GRID_NUMBERS);

  matrices.forEach((m, i) => {
    const { resolution, origin, tileWidth, tileHeight, limits = [Number.NaN, Number.NaN, Number.NaN, Number.NaN] } = m;
    const [width, height] = [m.matrixWidth ?? Infinity, m.matrixHeight ?? Infinity];

    numbers.set(
      [resolution, m.resolutionY ?? resolution, ...origin, tileWidth, tileHeight, width, height, ...limits],
      i * GRID_NUMBERS,
    );
  });

  return { ids: matrices.map((m) => m.id), numbers };
};

/** Where the tiles of a raster at `url` come from; `remote` reprojects a NITF image's in the workers */
const sourceOf = (options: RasterOptions, url: string, remote: RemoteReprojection): RasterSource => {
  const { grid = 'mercator', size = 256, loader } = options;

  // A NITF image: its tiles drawn from its blocks in the workers, in its own grid
  if (!loader && isNitf(url) && typeof grid === 'object') {
    const resolved = resolveGrid({ ...grid, crs: options.crs ?? grid.crs });
    const zooms = gridZooms(resolved);

    return {
      loader: gridLoader(url, resolved, size, remote),
      minZoom: options.minZoom ?? zooms.minZoom,
      maxZoom: options.maxZoom ?? zooms.maxZoom,
    };
  }
  // Another grid: planned by the engine, which sets its zooms where they are not given
  if (grid === 'equirectangular') {
    // `minZoom` and `maxZoom` are levels of the source: its level n has the pixel size of Mercator level n + 1 at the
    // equator
    return { loader: undefined, minZoom: (options.minZoom ?? 0) + 1, maxZoom: (options.maxZoom ?? 19) + 1 };
  }

  return { loader, minZoom: options.minZoom, maxZoom: options.maxZoom };
};

/** The raster layer's base: its source at the time shown, its settings read from the generated class */
export abstract class RasterLayerBase extends Layer {
  /** The time it shows, as `{time}` takes it (undefined: it does not follow the map's time) */
  #shown: string | undefined;
  /** What its tiles are drawn for besides their URL (a vector basemap's style zoom): another loads them again */
  #drawnFor = '';
  /** Whether its mask is data on the map, cutting its tiles as they load (a change of it loads them again) */
  #dataMasked: boolean;
  /** Where the tiles at a URL come from, for the last URL asked */
  #sourceAtUrl: { url: string; source: RasterSource } | undefined;
  readonly #remote: RemoteReprojection;

  /** @internal */
  constructor(
    map: GeoMap,
    private readonly options: RasterOptions,
  ) {
    super(map);
    this.#remote = map.remoteReprojection;
    this.checkMask(options.mask);
    this.#dataMasked = isDataMask(options.mask);
    if (options.time) this.whenRemoved.push(map.clock.watch(() => this.timeChanged()));
  }

  abstract getStyle(): RasterStyle;

  abstract getMask(): RasterMask | undefined;

  /** @internal */
  abstract setSource(source: EngineSource | undefined): void;

  /** @internal Its tiles loaded again for `key` (a vector basemap's style zoom), those shown kept until replaced */
  redraw(key: string): void {
    if (key === this.#drawnFor) return;
    this.#drawnFor = key;
    this.setSource(this.engineSource());
  }

  /** @internal The image of its tile `z`/`x`/`y` as it is served, without its mask (another raster's mask): past its
   * deepest level, its ancestor's part */
  tileImage(z: number, x: number, y: number, signal: AbortSignal): Promise<ImageBitmap | null> {
    const url = this.url();
    const { loader, maxZoom = 19 } = this.sourceAt(url);
    const { size = 256 } = this.options;

    return ancestorTiles(loader ? imageTiles(loader, size) : urlTiles(url), maxZoom)(z, x, y, signal);
  }

  /** @internal Its mask changed (`setMask`): a mask of data on the map, before or now, cuts its tiles as they load */
  protected maskChanged(mask: RasterMask | undefined): void {
    const reload = this.#dataMasked || isDataMask(mask);

    this.#dataMasked = isDataMask(mask);
    if (reload) this.setSource(this.engineSource());
  }

  /** Whether the page can cut its tiles by a mask of data, as it reads them: not where the engine plans them from
   * another grid and draws them on the GPU, its own or the other raster's of the mask (until the engine draws the masks,
   * slice 15) */
  private cutBy(mask: Exclude<RasterMask, { polygons: unknown }>): boolean {
    return !enginePlans(this.options) && !('raster' in mask && enginePlans(mask.raster.options));
  }

  /** @internal Throws where its mask is data on the map it cannot be cut by (`cutBy`): before `setMask` keeps or sends
   * anything, and at its creation */
  protected checkMask(mask: RasterMask | undefined): void {
    if (isDataMask(mask) && !this.cutBy(mask)) {
      throw new Error(
        'isard: a raster in another grid than Web Mercator can neither be masked by data on the map nor mask another raster yet: use a mask of polygons',
      );
    }
  }

  /** @internal What the engine's `addRaster` takes, at the time shown */
  protected engineValues() {
    const { opacity, saturation } = this.getStyle();
    const { size, ground = true, blankTiles } = this.options;

    this.#shown = this.timeKey();

    const { minZoom, maxZoom } = this.sourceAt(this.url());
    // Three numbers each: byte length, then the high and low words of the FNV-1a 64
    const blank = blankTiles?.flatMap(({ bytes, fnv1a }) => {
      const hash = BigInt(`0x${fnv1a}`);

      return [bytes, Number(hash >> 32n), Number(hash & 0xffffffffn)];
    });

    return {
      ...this.engineSource(),
      minZ: minZoom,
      maxZ: maxZoom,
      grid: engineGrid(this.options),
      opacity,
      saturation,
      size,
      ground,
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
    this.setSource(this.engineSource());
  }

  /** Where its tiles come from at the time shown, as the engine takes it: the template it knows them by (with what
   * they are drawn for), which it fills with the time */
  private engineSource(): EngineSource {
    const url = this.url();
    // A COG's file by its absolute URL: the workers read its tiles
    const source = isCogSource(this.options) ? absoluteUrl(this.options.url) : this.options.url;
    const template = this.#drawnFor ? `${source}#${this.#drawnFor}` : source;

    return { url: template, time: this.#shown, loader: this.drawn(url) };
  }

  /** The URL of the tiles at the time shown, for those the page draws (a NITF image's grid, masks) */
  private url(): string {
    const time = this.#shown;

    return time === undefined ? this.options.url : urlAtTime(this.options.url, time);
  }

  /** The source of the tiles at `url`, made once per URL */
  private sourceAt(url: string): RasterSource {
    if (this.#sourceAtUrl?.url !== url) this.#sourceAtUrl = { url, source: sourceOf(this.options, url, this.#remote) };

    return this.#sourceAtUrl.source;
  }

  /** What draws its tiles at `url` (none: the engine fetches them), within its mask when the mask is data on the map */
  private drawn(url: string): EngineDraw | undefined {
    const { loader } = this.sourceAt(url);
    const mask = this.getMask();
    const { size = 256 } = this.options;

    if (!isDataMask(mask) || !this.cutBy(mask)) return loader;

    const tiles = loader ? imageTiles(loader, size) : urlTiles(url);

    return maskedTiles(tiles, maskTiles(mask, size), mask.outside ?? false, size);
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

/** @internal A raster layer's source sent to the engine (`RasterLayerBase` always gives one) */
export const sendSource = (engine: Engine, id: number, source: EngineSource | undefined): void => {
  if (source) engine.setRasterSource(id, source.url, source.time, source.loader);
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
