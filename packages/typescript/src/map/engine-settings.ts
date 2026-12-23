/**
 * The settings of the map's engine: made from the options, given to each new engine (at creation, and again after a
 * device loss), with the page's request rules.
 */

import { type CogRead, type CogTile, tileBytes } from '../cartography/archives.ts';
import { seaOf } from '../cartography/basemaps.ts';
import { isNitfTile } from '../cartography/nitf.ts';
import type { Priority } from '../decoding/basemap/protocol.ts';
import {
  atmosphereSettings,
  bodySettings,
  haloSettings,
  type ReadsCogTile,
  rgb,
  type Settings,
  terrainSettings,
} from '../settings.ts';
import type { Collisions, Filled, GeoMapOptions, Projection } from '../types.ts';
import { requestRules, sendRules } from '../util/requests.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { touchScreen } from './quality.ts';

/** The settings of a map from its options; `earth`: the map is of the Earth */
export const mapSettings = (options: GeoMapOptions, earth: boolean, cogTile: ReadsCogTile): Settings => {
  const body = bodySettings(options.body);

  return {
    body,
    zoomRange: [options.minZoom ?? 0, options.maxZoom ?? 22],
    maxPitch: options.maxPitch ?? 70,
    globe: (options.projection ?? 'globe') === 'globe',
    plane: planeCode(options.projection),
    collisions: collisionSettings(options.collisions),
    orthographic: options.orthographic ?? false,
    sky: options.sky ?? true,
    atmosphere: atmosphereSettings(options.atmosphere),
    cogTile,
    terrain: terrainSettings(options.terrain),
    loading: options.loading ?? 'immediate',
    memory: memoryBudget(options.memory),
    background: rgb(options.background ?? (earth ? '#f2f2f0' : '#000000')),
    globeColor: earth ? seaOf('osm-positron') : rgb(body.color),
  };
};

/** The EPSG code of a flat view's projection (`'EPSG:2154'`, `'EPSG:5490'`), undefined for Web Mercator and the globe */
export const planeCode = (projection: Projection | undefined): number | undefined =>
  projection?.startsWith('EPSG:') ? Number(projection.slice(5)) : undefined;

/** What the camera does not go through (`GeoMapOptions.collisions`), its defaults filled in: the relief, 2 m under the
 * eye */
export const collisionSettings = ({
  ground = true,
  buildings = false,
  clearance = 2,
}: Collisions = {}): Filled<Collisions> => ({ ground, buildings, clearance });

/** A map's GPU memory budget in bytes (`GeoMapOptions.memory`): `'auto'` lower on a touch screen, a phone's or a
 * tablet's */
export const memoryBudget = (memory: number | 'auto' | undefined): number => {
  if (typeof memory === 'number' && memory > 0) return memory * 2 ** 20;

  return (touchScreen() ? 256 : 1024) * 2 ** 20;
};

/** The picture of a NITF image's tile at a URL, as the map's workers make it (`MapWorkers.nitfTile`) */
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

/** Gives a new engine the settings and the page's request rules; `nitfTiles` makes the tiles of its NITF images */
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

  const {
    zoomRange,
    maxPitch,
    globe,
    plane,
    collisions,
    orthographic,
    sky,
    atmosphere,
    terrain,
    loading,
    memory,
    background,
    globeColor,
  } = settings;

  // Before the layers: a raster's pool takes the budget as it is when the raster is made
  engine.setMemoryBudget(memory);
  engine.setZoomRange(...zoomRange);
  engine.setMaxPitch(maxPitch);
  engine.setGlobe(globe);
  engine.setPlane(plane);
  engine.setCollisions(collisions.ground, collisions.buildings, collisions.clearance);
  engine.setOrthographic(orthographic);
  engine.setSky(sky);
  engine.setAtmosphere(atmosphere);
  const credits = engine.setTerrain(terrain?.options, [], terrain?.cogs ?? []);

  if (terrain) terrain.attributions = credits;
  engine.setImmediateLoading(loading === 'immediate');
  engine.setBackground(...background);
  engine.setGlobeColor(...globeColor);
};
