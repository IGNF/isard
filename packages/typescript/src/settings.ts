/**
 * The settings of a map's engine from its options: the body, its halo, its relief, the sky. Kept by the map and
 * given to each new engine (at its creation, again after a device loss): those declared in Rust by `GeoMapApi`'s
 * `sendSettings`, the others (the body, the relief, the files' reader) by `applySettings`.
 */

import { type CogRead, type CogTile, tileBytes } from './cartography/archives.ts';
import { seaOf } from './cartography/basemaps.ts';
import { cogGrid } from './cartography/cog-grid.ts';
import { geoPackageGrid } from './cartography/geopackage.ts';
import { isNitfTile } from './cartography/nitf.ts';
import type { Priority } from './decoding/tasks.ts';
import { isCog, isGeoPackage } from './generated/map/module.ts';
import type { TerrainModel, TerrainOptions, TerrainSource } from './generated/types.ts';
import type { Engine } from './generated/wasm/isard_webgpu.js';
import { keptCopy } from './map/kept.ts';
import type {
  AtmosphereOptions,
  Basemap,
  CelestialBody,
  Collisions,
  Filled,
  GeoMapOptions,
  LoadingMode,
  Projection,
} from './types.ts';
import { absoluteUrl } from './util/absolute-url.ts';
import { colorOf } from './util/color.ts';
import { touchScreen } from './util/device.ts';
import { askAgainOf } from './util/fetch.ts';
import { requestRules, sendRules } from './util/requests.ts';

/** Reads a COG's tile for the engine (`cartography/archives.ts`, `cogTile`): in the map's workers when it has some */
export type ReadsCogTile = (
  url: string,
  priority: 'high' | 'low' | 'auto',
  signal: AbortSignal,
  read: CogRead,
) => Promise<CogTile | undefined>;

/** Settings replayed on a new engine after a GPU device loss */
export interface Settings {
  /** The body the map is drawn on, as given: the engine reads it (`isard_layers::backdrop::settings`) */
  body: CelestialBody | undefined;
  zoomRange: [min: number, max: number];
  maxPitch: number;
  /** The globe, Web Mercator's plane or a projected CRS's (`GeoMapOptions.projection`) */
  projection: Projection;
  /** What the camera does not go through (`GeoMapOptions.collisions`), its defaults filled in */
  collisions: Filled<Collisions>;
  /** Seen through parallel rays (`GeoMapOptions.orthographic`) */
  orthographic: boolean;
  sky: boolean;
  atmosphere: AtmosphereOptions | undefined;
  /** Reads the tiles of the COGs for the engine */
  cogTile: ReadsCogTile;
  terrain:
    | {
        /** What `setTerrain` took, as the engine reads it (JSON), each file given the index of its grid in
         * `fileGrids` */
        options: string;
        /** What reads the grid of each of its COGs (`cogGrid`) and GeoPackages (`geoPackageGrid`) from its file */
        fileGrids: FileGrid[];
        /** Credits of its models, as the engine gives them */
        attributions: string[];
      }
    | undefined;
  loading: LoadingMode;
  /** The GPU memory budget (bytes) */
  memory: number;
  background: [r: number, g: number, b: number];
  /** The Earth's globe under its tiles, the sea of its basemap; undefined off the Earth: the body's own color */
  globeColor: [r: number, g: number, b: number] | undefined;
}

/** What reads the grid of a relief's file with its first tile */
type FileGrid = ReturnType<typeof cogGrid> | ReturnType<typeof geoPackageGrid>;

/** The format of a source that is a file read in its own grid, by its `format`, else by its URL's extension;
 * undefined for another source */
const fileFormat = ({ format, url }: TerrainSource): 'cog' | 'geopackage' | undefined => {
  if (format === 'cog' || format === 'geopackage') return format;
  if (format !== undefined || url === undefined) return undefined;
  if (isCog(url)) return 'cog';

  return isGeoPackage(url) ? 'geopackage' : undefined;
};

/**
 * Relief settings from `setTerrain`'s value: undefined when off. The engine reads it (`true`, a model's name, the
 * options with their exaggeration) and its sources itself (`isard_layers::relief::presets`); the grid of each COG and
 * GeoPackage is read from its file with its first tile, which its source names by index
 */
export const terrainSettings = (terrain: boolean | TerrainModel | TerrainOptions | undefined): Settings['terrain'] => {
  if (!terrain) return undefined;
  if (typeof terrain !== 'object') return { options: JSON.stringify(terrain), fileGrids: [], attributions: [] };

  const fileGrids: FileGrid[] = [];
  const read = (source: TerrainSource): TerrainSource & { fileGrid?: number } => {
    const format = fileFormat(source);

    if (!format || source.url === undefined) return source;

    fileGrids.push(format === 'cog' ? cogGrid({ crs: source.crs, ramp: false }) : geoPackageGrid(source.crs));

    // Its file by its absolute URL: the workers read its tiles
    return { ...source, url: absoluteUrl(source.url), format, fileGrid: fileGrids.length - 1 };
  };
  const sources = terrain.sources?.map(read);
  const given = sources && sources.length > 0 ? { ...terrain, sources } : read(terrain);

  return { options: JSON.stringify(given), fileGrids, attributions: [] };
};

/** A CSS color to RGB 0-1 (its alpha dropped); an error naming `option` for what is not one */
export const rgb = (color: string, option = 'background'): [r: number, g: number, b: number] => {
  const [r, g, b] = colorOf(option, color);

  return [r, g, b];
};

/** The settings of a map whose options leave them out */
export const DEFAULTS = {
  minZoom: 0,
  maxZoom: 22,
  maxPitch: 70,
  projection: 'globe',
  loading: 'immediate',
  quality: 'high',
} as const satisfies Partial<GeoMapOptions>;

/** The basemap of a map given none: none off the Earth */
export const defaultBasemap = (earth: boolean): Basemap => (earth ? 'osm-positron' : 'none');

/** The color behind a map given none: black off the Earth */
export const defaultBackground = (earth: boolean): string => (earth ? '#f2f2f0' : '#000000');

/** The settings of a map from its options; `earth`: the map is of the Earth */
export const mapSettings = (options: GeoMapOptions, earth: boolean, cogTile: ReadsCogTile): Settings => {
  return {
    body: keptCopy(options.body),
    zoomRange: [options.minZoom ?? DEFAULTS.minZoom, options.maxZoom ?? DEFAULTS.maxZoom],
    maxPitch: options.maxPitch ?? DEFAULTS.maxPitch,
    projection: options.projection ?? DEFAULTS.projection,
    collisions: collisionSettings(options.collisions),
    orthographic: options.orthographic ?? false,
    sky: options.sky ?? true,
    atmosphere: keptCopy(options.atmosphere),
    cogTile,
    terrain: terrainSettings(options.terrain),
    loading: options.loading ?? DEFAULTS.loading,
    memory: memoryBudget(options.memory),
    background: rgb(options.background ?? defaultBackground(earth)),
    globeColor: earth ? seaOf('osm-positron') : undefined,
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
 * failure; one that will not be asked again, or whose credentials are refused, is said by its layer
 * (`FetchFailure::Final` and `Refused` of `isard-layers`) */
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

      const givenUp = error instanceof DOMException && error.name === 'AbortError';
      const askAgain = askAgainOf(error);
      const saidByItsLayer = askAgain === 'never' || askAgain === 'refused';

      if (!givenUp && !saidByItsLayer && !reported.has(file)) {
        reported.add(file);
        console.warn(`isard: ${file}: a tile could not be read (its next failures not reported)`, error);
      }
      throw error;
    }
  };
};

/** Gives a new engine the settings that are not declared in Rust and the page's request rules (the declared ones:
 * `GeoMapApi.sendSettings`); `nitfTiles` makes the tiles of its NITF images. A relief it refuses throws, unless
 * `refused` is given (after a GPU loss, where the relief may have been set with no engine to refuse it): told to it, and
 * the map goes on without relief */
export const applySettings = (
  engine: Engine,
  settings: Settings,
  nitfTiles: NitfTiles,
  refused?: (error: unknown) => void,
): void => {
  // The body first: the layers' shaders may take its size
  engine.setBody(settings.body);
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

  try {
    const credits = engine.setTerrain(terrain?.options, [], terrain?.fileGrids ?? []);

    if (terrain) terrain.attributions = credits;
  } catch (error) {
    if (!refused) throw error;
    settings.terrain = undefined;
    refused(error);
  }
  if (settings.globeColor) engine.setGlobeColor(...settings.globeColor);
};
