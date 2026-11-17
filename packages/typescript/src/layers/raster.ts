/** Raster tiles (basemaps, overlays) as a layer */

import type { CapDraw } from '../basemap/grid.ts';
import { ancestorTiles, isDataMask, maskedTiles, maskTiles, urlTiles } from '../map/raster-mask.ts';
import type { Drape, LayerHost, RasterMask, RasterOptions, RasterStyle, RasterTime } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import type { Geometry, Position } from './features.ts';
import { Layer } from './layers.ts';

/** Raster tiles (basemaps, overlays) */
export class RasterLayer extends Layer {
  /** @internal */
  constructor(
    map: LayerHost,
    private readonly options: Required<
      Omit<
        RasterOptions,
        'size' | 'loader' | 'grid' | 'attribution' | 'before' | 'ramp' | 'crs' | 'mask' | 'time' | 'blankTiles'
      >
    > & {
      size: number | undefined;
      loader: RasterOptions['loader'] | undefined;
      /** Draws its polar caps (a grid reaching past Web Mercator's tiles) */
      caps?: CapDraw | undefined;
      mask: RasterMask | undefined;
      time: RasterTime | undefined;
      blankTiles?: RasterOptions['blankTiles'];
    },
    /** The loaders of the tiles and polar caps of a URL (its `{time}` replaced), none where the engine fetches them */
    private readonly sourceFor: (url: string) => { loader: RasterOptions['loader']; caps?: CapDraw | undefined } = () =>
      options,
  ) {
    super(map);
    if (options.time) this.whenRemoved.push(map.clock.watch(() => this.timeChanged()));
  }

  /** The time it shows, as `{time}` takes it (undefined: it does not follow the map's time) */
  #shown: string | undefined;

  /** `{time}` at the map's time */
  private timeKey(): string | undefined {
    const { time } = this.options;

    return time && formatTime(time, this.map.clock.time);
  }

  /** What its tiles are drawn for besides their URL (a vector basemap's style zoom): another loads them again */
  #drawnFor = '';

  /** @internal Its tiles loaded again for `key` (a vector basemap's style zoom), those shown kept until replaced */
  redraw(key: string): void {
    if (key === this.#drawnFor) return;
    this.#drawnFor = key;
    if (this.id < 0) return;

    const url = this.url();
    const { loader, caps } = this.source(url);

    this.map.engine.setRasterSource(this.id, this.engineUrl(url), loader, caps);
    this.map.requestRender();
  }

  /** The URL the engine knows its tiles by: their URL, and what they are drawn for */
  private engineUrl(url: string): string {
    return this.#drawnFor ? `${url}#${this.#drawnFor}` : url;
  }

  /** The URL of the tiles at the time shown */
  private url(): string {
    const key = this.#shown;

    return key === undefined ? this.options.url : this.options.url.replaceAll(/\{time\}|%7Btime%7D/gi, key);
  }

  /** The map's time changed: the tiles of the time it falls on, if another */
  private timeChanged(): void {
    const key = this.timeKey();

    if (key === this.#shown) return;
    this.#shown = key;
    if (this.id < 0) return;

    const url = this.url();

    const { loader, caps } = this.source(url);

    this.map.engine.setRasterSource(this.id, this.engineUrl(url), loader, caps);
    this.map.requestRender();
  }

  /** The loaders of the tiles and polar caps of a URL, its tiles within its mask when the mask is data on the map (a
   * vector tiles' layer, another raster: `map/raster-mask.ts`) */
  private source(url: string): { loader: RasterOptions['loader']; caps?: CapDraw | undefined } {
    const { loader, caps } = this.sourceFor(url);
    const { mask, size = 256 } = this.options;

    if (!isDataMask(mask)) return { loader, caps };

    return { loader: maskedTiles(loader ?? urlTiles(url), maskTiles(mask, size), mask.outside ?? false, size), caps };
  }

  /** @internal The image of its tile `z`/`x`/`y` as it is served, without its mask (another raster's mask): past its
   * deepest level, its ancestor's part */
  tileImage(z: number, x: number, y: number, signal: AbortSignal): Promise<ImageBitmap | null> {
    const url = this.url();
    const { loader } = this.sourceFor(url);

    return ancestorTiles(loader ?? urlTiles(url), this.options.maxZoom)(z, x, y, signal);
  }

  /** Changes the opacity or saturation, the other kept */
  setStyle(style: Partial<RasterStyle>): void {
    this.options.opacity = style.opacity ?? this.options.opacity;
    this.options.saturation = style.saturation ?? this.options.saturation;
    this.map.engine.setRasterStyle(this.id, this.options.opacity, this.options.saturation);
    this.map.requestRender();
  }

  /** Shows the layer within another mask, or outside it (undefined: everywhere); its tiles load again */
  setMask(mask: RasterMask | undefined): void {
    const reload = isDataMask(this.options.mask) || isDataMask(mask);

    this.options.mask = mask;
    if (this.id >= 0) {
      sendMask(this.map.engine, this.id, mask);
      // A mask of data on the map cuts the tiles as they load
      if (reload) {
        const url = this.url();
        const { loader, caps } = this.source(url);

        this.map.engine.setRasterSource(this.id, this.engineUrl(url), loader, caps);
      }
    }
    this.map.requestRender();
  }

  /** @internal */
  protected create(engine: Engine): number {
    const { minZoom, maxZoom, opacity, saturation, size, ground, mask, blankTiles } = this.options;

    this.#shown = this.timeKey();

    const url = this.url();
    const { loader, caps } = this.source(url);
    const blank = blankTiles?.flatMap(({ bytes, fnv1a }) => {
      const hash = BigInt(`0x${fnv1a}`);

      return [bytes, Number(hash >> 32n), Number(hash & 0xffffffffn)];
    });
    const id = engine.addRaster(
      this.engineUrl(url),
      minZoom,
      maxZoom,
      opacity,
      saturation,
      size,
      loader,
      ground,
      caps,
      blank && Uint32Array.from(blank),
    );

    if (mask) sendMask(engine, id, mask);

    return id;
  }
}

/** The day of a time in UTC, `YYYY-MM-DD` */
const isoDay = (time: Date): string => time.toISOString().slice(0, 10);

/** @internal `{time}` of a raster of a series at time `now` (ms): the latest of its times at or before it (the first,
 * before them all), formatted */
export const formatTime = ({ times, format = isoDay }: RasterTime, now: number): string => {
  const sorted = (times ?? []).map(Number).sort((a, b) => a - b);
  const shown = sorted.reduce((found, t) => (t <= now ? t : found), sorted[0] ?? now);

  return format(new Date(shown));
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

/** Sends a mask of GeoJSON polygons to the engine, which cuts the tiles' slots; none for another mask (the tiles cut
 * as they load) */
const sendMask = (engine: Engine, id: number, mask: RasterMask | undefined): void => {
  const polygons = mask && 'polygons' in mask ? mask : undefined;
  const { coordinates, lengths, rings } = polygons
    ? maskRings(polygons)
    : { coordinates: new Float64Array(), lengths: new Uint32Array(), rings: new Uint32Array() };

  engine.setRasterMask(id, coordinates, lengths, rings, polygons?.outside ?? false);
};

/** @internal Sends the raster draped on 3D layer `id` (3D Tiles, extrusions): none until its raster is on the map */
export const sendDrape = (engine: Engine, id: number, drape: Drape | undefined): void => {
  const { raster, faces = 'up', opacity = 1 } = drape ?? {};

  engine.setDrape(id, raster && raster.id >= 0 ? raster.id : undefined, faces === 'all', opacity);
};
