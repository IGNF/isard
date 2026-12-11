/**
 * The settings of a map's engine from its options: the body, its halo, its relief, the sky. Kept by the map and
 * replayed on a new engine (after a device loss).
 */
import { isCog } from './cartography/cogloader.ts';
import type { CrsLike } from './geodesy/geodesy.api.ts';
import type {
  AtmosphereOptions,
  BodyOptions,
  CelestialBody,
  Collisions,
  LoadingMode,
  TerrainModel,
  TerrainOptions,
  TerrainSource,
} from './types.ts';
import { parseCssColor } from './util/color.ts';

/** Decodes the relief tiles of a URL for the engine: 256 × 256 altitudes, null where there is no tile */
export type TerrainLoader = (z: number, x: number, y: number, signal: AbortSignal) => Promise<Float32Array | null>;

/** The loaders of the relief a map makes (its workers'): of a COG, the same for the same file (the engine keeps its
 * tiles when only the exaggeration changes). The other sources are read by the engine (`isard_layers::relief`) */
export interface TerrainLoaders {
  cogTerrainLoader: (url: string, crs?: CrsLike) => TerrainLoader;
}

/** Settings replayed on a new engine after a GPU device loss */
export interface Settings {
  body: Required<BodyOptions>;
  zoomRange: [min: number, max: number];
  maxPitch: number;
  globe: boolean;
  /** The EPSG code of a flat view's projection (`ConicProjection`, `TransverseProjection`), undefined on Web Mercator
   * or the globe */
  plane: number | undefined;
  /** What the camera does not go through (`GeoMapOptions.collisions`), its defaults filled in */
  collisions: Required<Collisions>;
  /** Seen through parallel rays (`GeoMapOptions.orthographic`) */
  orthographic: boolean;
  sky: boolean;
  atmosphere: Float32Array | undefined;
  terrain:
    | {
        /** Its options as the engine reads them (JSON), each COG given the index of its loader in `loaders` */
        options: string;
        exaggeration: number;
        /** The loaders of its COGs, read by the page until the engine reprojects them */
        loaders: TerrainLoader[];
        /** Credits of its models, as the engine gives them */
        attributions: string[];
      }
    | undefined;
  loading: LoadingMode;
  /** The GPU memory budget (bytes) */
  memory: number;
  /** The budget of the 3D Tiles' tiles kept on the CPU as decoded (bytes) */
  tilesCache: number;
  background: [r: number, g: number, b: number];
  globeColor: [r: number, g: number, b: number];
}

/** The named bodies; a body's `color` is that of its globe under the tiles (the Earth's follows its basemap), its
 * `relief` the range of its ground (the Earth's dry land, from the Dead Sea to Everest). Mars: the sphere of its
 * equatorial radius (its data take planetocentric latitudes), a faint butterscotch halo of dust */
const BODIES: Record<Exclude<CelestialBody, BodyOptions>, Required<BodyOptions>> = {
  earth: { radius: 6378137, flattening: 1 / 298.257223563, atmosphere: true, color: '#cacaca', relief: [-450, 8900] },
  moon: { radius: 1737400, flattening: 0, atmosphere: false, color: '#77756f', relief: [-9200, 10800] },
  mars: {
    radius: 3396190,
    flattening: 0,
    atmosphere: 'rgba(232, 168, 120, 0.6)',
    color: '#b5714a',
    relief: [-8300, 21300],
  },
};

/** The Earth's halo, RGB 0-1 and its strength: what `atmosphere: true` draws */
const EARTH_HALO = Float32Array.of(0.42, 0.66, 1, 1);

/** A body from the option, its defaults filled in */
export const bodySettings = (body: CelestialBody | undefined): Required<BodyOptions> => {
  if (body === undefined || typeof body === 'string') return BODIES[body ?? 'earth'];

  const relief: [number, number] = [-0.01 * body.radius, 0.01 * body.radius];

  return { flattening: 0, atmosphere: false, color: '#808080', relief, ...body };
};

/** The halo of an atmosphere for the engine (RGB 0-1 and its strength, the color's alpha): undefined for none */
export const haloSettings = (atmosphere: boolean | string): Float32Array | undefined => {
  if (atmosphere === true) return EARTH_HALO;

  const color = atmosphere === false ? undefined : parseCssColor(atmosphere);

  return color && Float32Array.from(color);
};

/** The relief options of the option on */
const terrainOptions = (terrain: true | TerrainModel | TerrainOptions): TerrainOptions => {
  if (typeof terrain === 'string') return { model: terrain };

  return terrain === true ? {} : terrain;
};

/** Whether a source is a COG, which the page reads: said by its `format`, else by its URL's extension */
const isCogSource = (source: TerrainSource): boolean =>
  source.format === 'cog' || (source.format === undefined && source.url !== undefined && isCog(source.url));

/**
 * Relief settings from the option: undefined when off. The engine reads its sources itself (the named models, tiles of
 * raw floats or PNG encodings, DTED cells, several composed: `isard_layers::relief::presets`); each COG is read by a
 * loader of the page, which its source names by index
 */
export const terrainSettings = (
  terrain: boolean | TerrainModel | TerrainOptions | undefined,
  { cogTerrainLoader }: TerrainLoaders,
): Settings['terrain'] => {
  if (!terrain) return undefined;

  const { exaggeration = 1, ...options } = terrainOptions(terrain);
  const loaders: TerrainLoader[] = [];
  const read = (source: TerrainSource): TerrainSource & { loader?: number } => {
    if (!isCogSource(source) || source.url === undefined) return source;

    loaders.push(cogTerrainLoader(source.url, source.crs));

    return { ...source, format: 'cog', loader: loaders.length - 1 };
  };
  const sources = options.sources?.map(read);
  const given = sources && sources.length > 0 ? { ...options, sources } : read(options);

  return { options: JSON.stringify(given), exaggeration, loaders, attributions: [] };
};

/** Sky settings for the engine: colors (RGB 0-1) and blends, MapLibre's defaults */
export const atmosphereSettings = (options: AtmosphereOptions | undefined): Float32Array | undefined => {
  if (!options) return undefined;

  return Float32Array.from([
    ...rgb(options.skyColor ?? '#9cc7ec'),
    ...rgb(options.horizonColor ?? '#e8f1f8'),
    ...rgb(options.fogColor ?? '#f2f5f8'),
    options.skyHorizonBlend ?? 0.6,
    options.horizonFogBlend ?? 0.7,
    options.fogGroundBlend ?? 0.4,
  ]);
};

/** A CSS color to RGB 0-1 (its alpha dropped); black if unknown */
export const rgb = (color: string): [r: number, g: number, b: number] => {
  const [r, g, b] = parseCssColor(color) ?? [0, 0, 0, 1];

  return [r, g, b];
};
