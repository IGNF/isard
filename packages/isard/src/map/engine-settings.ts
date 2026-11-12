/**
 * The settings of the map's engine: made from the options, given to each new engine (at creation, and again after a
 * context loss), with the page's request rules.
 */

import { SEA } from '../basemap/basemaps.ts';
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
import { allowedUrl, type RequestRules, requestRules } from '../util/requests.ts';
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
    groundClearance: groundClearance(options.collisions),
    orthographic: options.orthographic ?? false,
    sky: options.sky ?? true,
    atmosphere: atmosphereSettings(options.atmosphere),
    terrain: terrainSettings(options.terrain, options.body, body, loaders),
    loading: options.loading ?? 'immediate',
    memory: memoryBudget(options.memory),
    background: rgb(options.background ?? (earth ? '#f2f2f0' : '#000000')),
    globeColor: earth ? SEA['osm-positron'] : rgb(body.color),
  };
};

/** The EPSG code of a flat view's projection (`'EPSG:2154'`, `'EPSG:5490'`), undefined for Web Mercator and the globe */
export const planeCode = (projection: Projection | undefined): number | undefined =>
  projection?.startsWith('EPSG:') ? Number(projection.slice(5)) : undefined;

/** The eye's least height above the relief (metres) from `GeoMapOptions.collisions`, undefined when off */
export const groundClearance = (collisions: Collisions | undefined): number | undefined =>
  (collisions?.ground ?? true) ? (collisions?.clearance ?? GROUND_CLEARANCE) : undefined;

/** The eye's least height above the relief by default (metres) */
const GROUND_CLEARANCE = 2;

/** A map's GPU memory budget in bytes (`GeoMapOptions.memory`): `'auto'` lower on a touch screen, a phone's or a
 * tablet's */
export const memoryBudget = (memory: number | 'auto' | undefined): number => {
  if (typeof memory === 'number' && memory > 0) return memory * 2 ** 20;

  return (touchScreen() ? 256 : 1024) * 2 ** 20;
};

/** Gives a new engine the settings and the page's request rules */
export const applySettings = (engine: Engine, settings: Settings): void => {
  // The body first: the layers' shaders may take its size
  const { radius, flattening, atmosphere: air, relief } = settings.body;

  engine.setBody(radius, flattening, haloSettings(air), ...relief);
  sendRules(engine, requestRules());

  const {
    zoomRange,
    maxPitch,
    globe,
    plane,
    groundClearance,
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
  engine.setGroundCollision(groundClearance !== undefined, groundClearance ?? Number.NaN);
  engine.setOrthographic(orthographic);
  engine.setSky(sky);
  engine.setAtmosphere(atmosphere);
  engine.setTerrain(terrain?.url, terrain?.exaggeration ?? 1, terrain?.maxZoom, terrain?.geoid, terrain?.loader);
  engine.setImmediateLoading(loading === 'immediate');
  engine.setBackground(...background);
  engine.setGlobeColor(...globeColor);
};

/** The page's request rules to an engine (its own requests: raster tiles, tilesets, point clouds): the headers, the
 * origins allowed */
export const sendRules = (engine: Engine, { headers, origins }: RequestRules): void => {
  engine.setRequestHeaders(
    headers.map(([prefix]) => prefix),
    Uint32Array.from(headers, ([, set]) => Object.keys(set).length),
    headers.flatMap(([, set]) => Object.entries(set).flat()),
  );
  engine.setUrlCheck(origins ? allowedUrl : undefined);
};
