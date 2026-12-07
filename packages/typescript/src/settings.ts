/**
 * The settings of a map's engine from its options: the body, its halo, its relief, the sky. Kept by the map and
 * replayed on a new engine (after a device loss).
 */
import {
  BODY_TERRAINS,
  IGN_ATTRIBUTION,
  IMAGE_SERVER,
  imageServerTerrain,
  TERRAIN_TILES,
  TERRAIN_TILES_ATTRIBUTION,
  TERRAIN_URL,
} from './cartography/basemaps.ts';
import { isCog } from './cartography/cogloader.ts';
import type { CrsLike } from './geodesy/geodesy.api.ts';
import { composedTerrainLoader, float32Loader } from './relief/composed.ts';
import { dtedMaxZoom, dtedTerrainLoader, isDted } from './relief/dted-relief.ts';
import type { PngEncoding } from './relief/terrain.ts';
import type {
  AtmosphereOptions,
  BodyOptions,
  CelestialBody,
  Collisions,
  LoadingMode,
  TerrainFormat,
  TerrainModel,
  TerrainOptions,
  TerrainSource,
} from './types.ts';
import { parseCssColor } from './util/color.ts';

/** Decodes the relief tiles of a URL for the engine: 256 × 256 altitudes, null where there is no tile */
export type TerrainLoader = (z: number, x: number, y: number, signal: AbortSignal) => Promise<Float32Array | null>;

/** The loaders of the relief a map makes (its workers'): of PNG tiles in an encoding, the same for the same tiles (the
 * engine keeps its tiles when only the exaggeration changes), and of a COG */
export interface TerrainLoaders {
  terrainLoader: (url: string, encoding: PngEncoding, floor?: number) => TerrainLoader;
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
        url: string;
        exaggeration: number;
        maxZoom: number;
        geoid: boolean;
        /** Decodes the tiles of `url` for the engine (an encoding other than raw floats) */
        loader?: TerrainLoader;
        /** Credits of its models */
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

/** One source of relief: its URL, finest level, loader (an encoding other than raw floats), whether its altitudes
 * take the geoid by default, its credits */
interface SourceSettings {
  url: string;
  maxZoom: number;
  loader?: TerrainLoader;
  geoid: boolean;
  attribution?: string;
}

/** A source of relief from its options. On the Earth the Terrain Tiles by default (worldwide, Terrarium PNGs decoded
 * by `terrainLoader`) or the IGN terrain model (France, raised by the geoid); NASA's on the Moon and Mars; an ArcGIS
 * image service asked for in the body's Mercator; a Cloud-Optimized GeoTIFF (`cogTerrainLoader`); a DTED cell. Its
 * credits its `attribution`, else its model's */
const sourceSettings = (
  options: Omit<TerrainSource, 'height' | 'bounds' | 'mask' | 'mode'>,
  body: CelestialBody | undefined,
  radius: number,
  loaders: TerrainLoaders,
): SourceSettings => {
  const settings = modelSettings(options, body, radius, loaders);

  return options.attribution === undefined ? settings : { ...settings, attribution: options.attribution };
};

/** What a URL of altitudes is by its extension: a COG, a DTED cell, else tiles */
const formatOf = (url: string): TerrainFormat | undefined => {
  if (isCog(url)) return 'cog';

  return isDted(url) ? 'dted' : undefined;
};

/** A source of relief from its options, credited as its model is (`sourceSettings`) */
const modelSettings = (
  options: Omit<TerrainSource, 'height' | 'bounds' | 'mask' | 'mode'>,
  body: CelestialBody | undefined,
  radius: number,
  { terrainLoader, cogTerrainLoader }: TerrainLoaders,
): SourceSettings => {
  const earth = (body ?? 'earth') === 'earth';

  if (options.url === undefined && earth) {
    if (options.model === 'ign') {
      return { url: TERRAIN_URL, maxZoom: options.maxZoom ?? 15, geoid: true, attribution: IGN_ATTRIBUTION };
    }

    return {
      url: TERRAIN_TILES.url,
      maxZoom: options.maxZoom ?? TERRAIN_TILES.maxZoom,
      geoid: false,
      // The sea floor of the model at sea level: the oceans stay flat under the basemap's water
      loader: terrainLoader(TERRAIN_TILES.url, 'terrarium', 0),
      attribution: TERRAIN_TILES_ATTRIBUTION,
    };
  }

  const preset = body === 'moon' || body === 'mars' ? BODY_TERRAINS[body] : undefined;
  const url = options.url ?? preset?.url;

  if (url === undefined) throw new Error('isard: the relief of this body needs a url');

  const format = options.format ?? formatOf(url);

  // A Cloud-Optimized GeoTIFF: its tiles read by range requests, reprojected
  if (format === 'cog') {
    return { url, maxZoom: options.maxZoom ?? 15, geoid: false, loader: cogTerrainLoader(url, options.crs) };
  }
  // A DTED cell: read whole, its tiles sampled from it; within its degree, the sources before it beyond
  if (format === 'dted') {
    return { url, maxZoom: options.maxZoom ?? dtedMaxZoom(url), geoid: false, loader: dtedTerrainLoader(url) };
  }

  const encoding = options.encoding ?? 'float32';

  // PNG encodings are fetched tile by tile: a {bbox} or an image service would be fetched as it is
  if (
    encoding !== 'float32' &&
    (IMAGE_SERVER.test(url) || !/\{z\}/.test(url) || !/\{x\}/.test(url) || !/\{y\}/.test(url))
  ) {
    throw new Error(`isard: the '${encoding}' terrain encoding takes a tile URL with {z}, {x} and {y} (${url})`);
  }

  return {
    url: IMAGE_SERVER.test(url) ? imageServerTerrain(url, earth, radius) : url,
    maxZoom: options.maxZoom ?? (options.url === undefined && preset ? preset.maxZoom : 15),
    geoid: false,
    ...(encoding === 'float32' ? {} : { loader: terrainLoader(url, encoding) }),
    // NASA's credits for its models
    ...(options.url === undefined && preset ? { attribution: preset.attribution } : {}),
  };
};

/** Below the lowest of a body's relief by this much, an altitude is no-data (the engine's margin) */
const NO_DATA_MARGIN = 800;

/** The composed loaders made for the same sources, kept: the engine keeps its tiles when only the exaggeration
 * changes */
const composedLoaders = new WeakMap<TerrainLoaders, Map<string, TerrainLoader>>();

/** The relief composed of `sources`: one loader laying each source over those before it, the geoid taken by all of
 * them if one takes it (no step at the edge of one), the credits of all */
const composedSettings = (
  sources: TerrainSource[],
  options: TerrainOptions,
  body: CelestialBody | undefined,
  { radius, relief }: Required<BodyOptions>,
  loaders: TerrainLoaders,
): Omit<NonNullable<Settings['terrain']>, 'exaggeration'> => {
  // A constant height is a source of its own, unless the source names a model or a URL
  const composed = sources.map((source) => {
    const settings =
      source.height === undefined || source.url !== undefined || source.model !== undefined
        ? sourceSettings(source, body, radius, loaders)
        : undefined;
    const where = {
      ...(source.bounds ? { bounds: source.bounds } : {}),
      ...(source.mask ? { mask: source.mask } : {}),
      mode: source.mode ?? 'replace',
    };

    return {
      settings,
      source: settings
        ? { load: settings.loader ?? float32Loader(settings.url, radius), maxZoom: settings.maxZoom, ...where }
        : { height: source.height ?? 0, maxZoom: 15, ...where },
    };
  });
  const settings = composed.map((c) => c.settings);
  const key = JSON.stringify([sources, relief]);
  const kept = composedLoaders.get(loaders) ?? new Map<string, TerrainLoader>();
  const loader =
    kept.get(key) ??
    composedTerrainLoader(
      composed.map((c) => c.source),
      relief[0] - NO_DATA_MARGIN,
    );
  const credits = [...new Set(settings.flatMap((s) => (s?.attribution === undefined ? [] : [s.attribution])))];

  kept.set(key, loader);
  composedLoaders.set(loaders, kept);

  return {
    url: `composed:${key}`,
    maxZoom: options.maxZoom ?? Math.max(...settings.map((s) => s?.maxZoom ?? 0)),
    geoid: options.geoid ?? settings.some((s) => s?.geoid),
    loader,
    attributions: credits,
  };
};

/** Relief settings from the option: undefined when off; one source, or several composed (`sources`) */
export const terrainSettings = (
  terrain: boolean | TerrainModel | TerrainOptions | undefined,
  body: CelestialBody | undefined,
  bodyOptions: Required<BodyOptions>,
  loaders: TerrainLoaders,
): Settings['terrain'] => {
  if (!terrain) return undefined;

  const options = terrainOptions(terrain);
  const exaggeration = options.exaggeration ?? 1;

  if (options.sources && options.sources.length > 0) {
    return { ...composedSettings(options.sources, options, body, bodyOptions, loaders), exaggeration };
  }

  const { geoid, attribution, ...source } = sourceSettings(options, body, bodyOptions.radius, loaders);

  return {
    ...source,
    exaggeration,
    geoid: options.geoid ?? geoid,
    attributions: attribution === undefined ? [] : [attribution],
  };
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
