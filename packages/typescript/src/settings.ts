/**
 * The settings of a map's engine from its options: the body, its halo, its relief, the sky. Kept by the map and
 * replayed on a new engine (after a device loss).
 */

import { absoluteUrl, type CogRead, type CogTile, cogGrid, isCog } from './cartography/archives.ts';
import type { TerrainModel, TerrainOptions, TerrainSource } from './types.api.ts';
import type { AtmosphereOptions, BodyOptions, CelestialBody, Collisions, Filled, LoadingMode } from './types.ts';
import { parseCssColor } from './util/color.ts';
import { defined } from './util/defined.ts';

/** Reads a COG's tile for the engine (`cartography/archives.ts`, `cogTile`): in the map's workers when it has some */
export type ReadsCogTile = (
  url: string,
  priority: 'high' | 'low' | 'auto',
  signal: AbortSignal,
  read: CogRead,
) => Promise<CogTile | undefined>;

/** Settings replayed on a new engine after a GPU device loss */
export interface Settings {
  body: Filled<BodyOptions>;
  zoomRange: [min: number, max: number];
  maxPitch: number;
  globe: boolean;
  /** The EPSG code of a flat view's projection (`ConicProjection`, `TransverseProjection`), undefined on Web Mercator
   * or the globe */
  plane: number | undefined;
  /** What the camera does not go through (`GeoMapOptions.collisions`), its defaults filled in */
  collisions: Filled<Collisions>;
  /** Seen through parallel rays (`GeoMapOptions.orthographic`) */
  orthographic: boolean;
  sky: boolean;
  atmosphere: Float32Array | undefined;
  /** Reads the tiles of the COGs for the engine */
  cogTile: ReadsCogTile;
  terrain:
    | {
        /** What `setTerrain` took, as the engine reads it (JSON), each COG given the index of its grid in `cogs` */
        options: string;
        /** What reads the grid of each of its COGs from its file (`cogGrid`) */
        cogs: ReturnType<typeof cogGrid>[];
        /** Credits of its models, as the engine gives them */
        attributions: string[];
      }
    | undefined;
  loading: LoadingMode;
  /** The GPU memory budget (bytes) */
  memory: number;
  background: [r: number, g: number, b: number];
  globeColor: [r: number, g: number, b: number];
}

/** The named bodies; a body's `color` is that of its globe under the tiles (the Earth's follows its basemap), its
 * `relief` the range of its ground (the Earth's dry land, from the Dead Sea to Everest). Mars: the sphere of its
 * equatorial radius (its data take planetocentric latitudes), a faint butterscotch halo of dust */
const BODIES: Record<Exclude<CelestialBody, BodyOptions>, Filled<BodyOptions>> = {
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
export const bodySettings = (body: CelestialBody | undefined): Filled<BodyOptions> => {
  if (body === undefined || typeof body === 'string') return BODIES[body ?? 'earth'];

  const relief: [number, number] = [-0.01 * body.radius, 0.01 * body.radius];

  return { radius: body.radius, flattening: 0, atmosphere: false, color: '#808080', relief, ...defined(body) };
};

/** The halo of an atmosphere for the engine (RGB 0-1 and its strength, the color's alpha): undefined for none */
export const haloSettings = (atmosphere: boolean | string): Float32Array | undefined => {
  if (atmosphere === true) return EARTH_HALO;

  const color = atmosphere === false ? undefined : parseCssColor(atmosphere);

  return color && Float32Array.from(color);
};

/** Whether a source is a COG: said by its `format`, else by its URL's extension */
const isCogSource = (source: TerrainSource): boolean =>
  source.format === 'cog' || (source.format === undefined && source.url !== undefined && isCog(source.url));

/**
 * Relief settings from `setTerrain`'s value: undefined when off. The engine reads it (`true`, a model's name, the
 * options with their exaggeration) and its sources itself (`isard_layers::relief::presets`); each COG's grid is read
 * from its file with its first tile (`cogGrid`), which its source names by index
 */
export const terrainSettings = (terrain: boolean | TerrainModel | TerrainOptions | undefined): Settings['terrain'] => {
  if (!terrain) return undefined;
  if (typeof terrain !== 'object') return { options: JSON.stringify(terrain), cogs: [], attributions: [] };

  const cogs: ReturnType<typeof cogGrid>[] = [];
  const read = (source: TerrainSource): TerrainSource & { cog?: number } => {
    if (!isCogSource(source) || source.url === undefined) return source;

    cogs.push(cogGrid({ crs: source.crs, ramp: false }));

    // Its file by its absolute URL: the workers read its tiles
    return { ...source, url: absoluteUrl(source.url), format: 'cog', cog: cogs.length - 1 };
  };
  const sources = terrain.sources?.map(read);
  const given = sources && sources.length > 0 ? { ...terrain, sources } : read(terrain);

  return { options: JSON.stringify(given), cogs, attributions: [] };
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
