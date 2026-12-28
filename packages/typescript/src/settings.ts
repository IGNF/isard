/**
 * The settings of a map's engine from its options: the body, its halo, its relief, the sky. Kept by the map and
 * given to each new engine (at its creation, again after a device loss): those declared in Rust by `GeoMapApi`'s
 * `sendSettings`, the others (the body, the relief, the files' reader) by `applySettings`.
 */

import { absoluteUrl, type CogRead, type CogTile, isCog, tileBytes } from './cartography/archives.ts';
import { seaOf } from './cartography/basemaps.ts';
import { cogGrid } from './cartography/cog-grid.ts';
import { isNitfTile } from './cartography/nitf.ts';
import type { Priority } from './decoding/tasks.ts';
import type { TerrainModel, TerrainOptions, TerrainSource } from './types.api.ts';
import type {
  AtmosphereOptions,
  BodyOptions,
  CelestialBody,
  Collisions,
  Filled,
  GeoMapOptions,
  LoadingMode,
  Projection,
} from './types.ts';
import { parseCssColor } from './util/color.ts';
import { defined } from './util/defined.ts';
import { touchScreen } from './util/device.ts';
import { requestRules, sendRules } from './util/requests.ts';
import type { Engine } from './wasm/isard_webgpu.js';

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
  /** The globe, Web Mercator's plane or a projected CRS's (`GeoMapOptions.projection`) */
  projection: Projection;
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

/** The color behind a map given none: black off the Earth */
export const defaultBackground = (earth: boolean): string => (earth ? '#f2f2f0' : '#000000');

/** The settings of a map from its options; `earth`: the map is of the Earth */
export const mapSettings = (options: GeoMapOptions, earth: boolean, cogTile: ReadsCogTile): Settings => {
  const body = bodySettings(options.body);

  return {
    body,
    zoomRange: [options.minZoom ?? 0, options.maxZoom ?? 22],
    maxPitch: options.maxPitch ?? 70,
    projection: options.projection ?? 'globe',
    collisions: collisionSettings(options.collisions),
    orthographic: options.orthographic ?? false,
    sky: options.sky ?? true,
    atmosphere: atmosphereSettings(options.atmosphere),
    cogTile,
    terrain: terrainSettings(options.terrain),
    loading: options.loading ?? 'immediate',
    memory: memoryBudget(options.memory),
    background: rgb(options.background ?? defaultBackground(earth)),
    globeColor: earth ? seaOf('osm-positron') : rgb(body.color),
  };
};

/** The EPSG code of a flat view's projection (`'EPSG:2154'`, `'EPSG:5490'`), undefined for Web Mercator and the globe */
export const planeCode = (projection: Projection | undefined): number | undefined =>
  projection?.startsWith('EPSG:') ? Number(projection.slice(5)) : undefined;

/** The engine's values of the projection kept (`setProjection`): the globe or not, a flat view's EPSG code */
export const projectionArgs = (projection: Projection): [boolean, number | undefined] => [
  projection === 'globe',
  planeCode(projection),
];

/** What the camera does not go through (`GeoMapOptions.collisions`), its defaults filled in: the relief, 2 m under the
 * eye */
export const collisionSettings = ({
  ground = true,
  buildings = false,
  clearance = 2,
}: Collisions = {}): Filled<Collisions> => ({ ground, buildings, clearance });

/** The engine's values of the collisions kept (`setCollisions`) */
export const collisionArgs = ({ ground, buildings, clearance }: Filled<Collisions>): [boolean, boolean, number] => [
  ground,
  buildings,
  clearance,
];

/** The engine's value of a loading mode (`setImmediateLoading`) */
export const immediateLoading = (mode: LoadingMode): [boolean] => [mode === 'immediate'];

/** A map's GPU memory budget in bytes (`GeoMapOptions.memory`): `'auto'` lower on a touch screen, a phone's or a
 * tablet's */
export const memoryBudget = (memory: number | 'auto' | undefined): number => {
  if (typeof memory === 'number' && memory > 0) return memory * 2 ** 20;

  return (touchScreen() ? 256 : 1024) * 2 ** 20;
};

/** The picture of a NITF image's tile at a URL, as the map's workers make it (`MapEngines.nitfTile`) */
export type NitfTiles = (
  url: string,
  priority: Priority,
  signal: AbortSignal,
) => Promise<Uint8Array<ArrayBuffer> | undefined>;

/** A reader of the tiles of files (`Engine.setArchiveReader`) that says the first failure of each file on the
 * console: the engine asks a failed tile again after a pause without a word, so that a file that cannot be read at
 * all (its module not found, a format not read) would otherwise fail in silence for ever. A request given up is no
 * failure */
export const reportingFirstFailure = <A extends [url: string, ...rest: unknown[]], T>(
  read: (...args: A) => Promise<T>,
): ((...args: A) => Promise<T>) => {
  const reported = new Set<string>();

  return async (...args) => {
    try {
      return await read(...args);
    } catch (error) {
      // The file: the tile's URL without its level, column and row
      const file = args[0].replace(/(?:\/[^/]+){3}$/, '');

      if (!(error instanceof DOMException && error.name === 'AbortError') && !reported.has(file)) {
        reported.add(file);
        console.warn(`isard: ${file}: a tile could not be read (its next failures not reported)`, error);
      }
      throw error;
    }
  };
};

/** Gives a new engine the settings that are not declared in Rust and the page's request rules (the declared ones:
 * `GeoMapApi.sendSettings`); `nitfTiles` makes the tiles of its NITF images */
export const applySettings = (engine: Engine, settings: Settings, nitfTiles: NitfTiles): void => {
  // The body first: the layers' shaders may take its size
  const { radius, flattening, atmosphere: air, relief } = settings.body;

  engine.setBody(radius, flattening, haloSettings(air), ...relief);
  sendRules(engine, requestRules());
  // The tiles of a file, read by the module loaded with the first one: the bytes of a PMTiles or MBTiles archive's or
  // of a GeoPackage's tile table (the source tiles of its grid, which the engine plans), a COG's tile as an image or
  // as values and the picture of a NITF image's, made in the map's workers
  engine.setArchiveReader(
    reportingFirstFailure(
      (
        url: string,
        priority: Priority,
        signal: AbortSignal,
        cog?: CogRead,
      ): Promise<Uint8Array<ArrayBuffer> | CogTile | undefined> => {
        if (isNitfTile(url)) return nitfTiles(url, priority, signal);

        return cog === undefined ? tileBytes(url, priority, signal) : settings.cogTile(url, priority, signal, cog);
      },
    ),
  );

  // Before the layers: a raster's pool takes the budget as it is when the raster is made
  engine.setMemoryBudget(settings.memory);

  const { terrain } = settings;
  const credits = engine.setTerrain(terrain?.options, [], terrain?.cogs ?? []);

  if (terrain) terrain.attributions = credits;
  engine.setGlobeColor(...settings.globeColor);
};
