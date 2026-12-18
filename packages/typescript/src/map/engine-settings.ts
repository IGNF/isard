/**
 * The settings of the map's engine: made from the options, given to each new engine (at creation, and again after a
 * device loss), with the page's request rules.
 */

import { tileBytes } from '../cartography/archives.ts';
import { seaOf } from '../cartography/basemaps.ts';
import { geoPackageTile } from '../cartography/geopackage-tiles.ts';
import { isNitfTile } from '../cartography/nitf-layer.ts';
import type { Priority } from '../decoding/basemap/protocol.ts';
import {
  atmosphereSettings,
  bodySettings,
  haloSettings,
  rgb,
  type Settings,
  type TerrainLoaders,
  terrainSettings,
} from '../settings.ts';
import type { Collisions, GeoMapOptions, Projection } from '../types.ts';
import { requestRules, sendRules } from '../util/requests.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { touchScreen } from './quality.ts';

/** The settings of a map from its options; `earth`: the map is of the Earth */
export const mapSettings = (options: GeoMapOptions, earth: boolean, loaders: TerrainLoaders): Settings => {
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
    terrain: terrainSettings(options.terrain, loaders),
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
}: Collisions = {}): Required<Collisions> => ({ ground, buildings, clearance });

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

/** Gives a new engine the settings and the page's request rules; `nitfTiles` makes the tiles of its NITF images */
export const applySettings = (engine: Engine, settings: Settings, nitfTiles: NitfTiles): void => {
  // The body first: the layers' shaders may take its size
  const { radius, flattening, atmosphere: air, relief } = settings.body;

  engine.setBody(radius, flattening, haloSettings(air), ...relief);
  sendRules(engine, requestRules());
  // The raster tiles of a PMTiles or MBTiles file, read by the archives module loaded with the first one, a
  // GeoPackage's tiles and a NITF image's (the source tiles of their grids, which the engine plans)
  engine.setArchiveReader((url: string, priority: Priority, signal: AbortSignal) => {
    if (isNitfTile(url)) return nitfTiles(url, priority, signal);

    return geoPackageTile(url) || tileBytes(url, priority, signal);
  });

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
  const credits = engine.setTerrain(terrain?.options, terrain?.loaders ?? []);

  if (terrain) terrain.attributions = credits;
  engine.setImmediateLoading(loading === 'immediate');
  engine.setBackground(...background);
  engine.setGlobeColor(...globeColor);
};
