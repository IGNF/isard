/**
 * The 3D models a vector basemap places in its tiles around the view (`VectorTiles.trees`, `lamps`, `furniture`): a
 * model layer per kind, and per kind's simplified model far away, filled by the engine's layer of placed things
 * (`isard_layers::city::placed::layer`). The engine follows the view, asks the basemap worker of each tile what it
 * places there and chooses the instances drawn; this file gives it the options and is the page's side of its tasks.
 */

import type { ModelLayer, ModelOptions } from '../../city/models.api.ts';
import { type TreeColors, treeModel } from '../../city/trees.ts';
import type { BasemapResponse } from '../../decoding/basemap/protocol.ts';
import { loadedEngine } from '../../engine-loader.ts';
import type { Layer } from '../../layers/layers.ts';
import type { StyleLayer } from '../../style/vectorstyle.ts';
import type { Placement } from '../../types.ts';
import type { PlacedTaskHost } from '../../wasm/isard_webgpu.js';
import { isStreet } from './companions.ts';
import type { VectorTilesContext } from './context.ts';
import { STREET_ZOOM } from './tiles.ts';

/** The kinds of street furniture, a model each, in the order of their numbers
 * (`isard_layers::city::placed::furniture::Kind`) */
const FURNITURE = ['shelter', 'bin', 'postbox', 'fountain', 'rack', 'bench'] as const;

/** Metres around the ground under the camera where every tree is drawn in full at zoom 16 (twice as far a zoom level
 * out); past them, simplified (`broadleaved-far`, `conifer-far`) */
const TREES_NEAR: [metres: number, zoom: number] = [350, 16];

/** The simplified trees far away: kept four times as densely as the full ones would be (four times fewer triangles
 * each: a tree twice as far kept as often), three times as many drawn at most */
const FAR_TREES = { density: 4, instances: 3 };

/** Metres around the ground under the camera where every lamp is drawn at zoom 17; past them, fewer and fewer */
const LAMPS_NEAR: [metres: number, zoom: number] = [250, 17];

/** Metres around the ground under the camera where every piece of furniture is drawn at zoom 17 */
const FURNITURE_NEAR: [metres: number, zoom: number] = [160, 17];

/** The options of `VectorTiles.trees` */
export interface TreesOptions extends Placement {
  layers?: (layer: StyleLayer) => boolean;
  spacing?: number | ((layer: StyleLayer) => number);
  minZoom?: number;
  maxTiles?: number;
  maxTrees?: number;
  maxInstances?: number;
  colors?: Partial<TreeColors>;
  url?: string;
  data?: ArrayBuffer | ArrayBufferView<ArrayBuffer>;
}

/** The options of `VectorTiles.lamps` */
export interface LampsOptions extends Placement {
  /** The line layers of the streets lit (default: the roads, as the streets glowing at night) */
  layers?: (layer: StyleLayer) => boolean;
  /** Metres between two lamps along a street (default 30, every other one on its other side) */
  spacing?: number;
  /** From this zoom on (default 16) */
  minZoom?: number;
  maxTiles?: number;
  /** Lamps in a tile at most (default 20000) */
  maxLamps?: number;
  /** Lamps drawn at most (default 15000) */
  maxInstances?: number;
  /** The color of their light at night (CSS; default a warm white) */
  light?: string;
}

/** The options of `VectorTiles.furniture` */
export interface FurnitureOptions extends Placement {
  /** From this zoom on (default 16.5) */
  minZoom?: number;
  maxTiles?: number;
  /** Pieces in a tile at most (default 20000) */
  maxObjects?: number;
  /** Pieces drawn at most (default 12000) */
  maxInstances?: number;
}

/** A model: a glTF binary's URL or bytes, or one isard makes */
type Model = Pick<ModelOptions, 'url' | 'data' | 'builtIn' | 'colors'>;

/** What a kind of placed things is made of */
interface Placing {
  /** A model per kind; a kind past them drawn with the first */
  models: [Model, ...Model[]];
  /** Past the near radius, the kinds' simplified models (as many) */
  far?: Model[];
  /** The style layers the worker places on (the tiles' source and its levels) */
  layers: (layer: StyleLayer) => boolean;
  /** The engine's options given the worker's style layers (`PlacedOptions::parse`), but for `models` and `level` */
  options: (layers: StyleLayer[]) => Record<string, unknown>;
  before?: Layer | undefined;
}

/** The layers of the things placed: one per kind, then one per kind's simplified model; the first holds the others
 * (`Layer.companions`) and the engine's layer of placed things goes with it */
const placed = (context: VectorTilesContext, placing: Placing): ModelLayer => {
  const { map } = context;
  const add = (model: Model) =>
    map.addModels({ ...model, instances: [], ...(placing.before && { before: placing.before }) });
  const [first, ...more] = placing.models;
  const layers: [ModelLayer, ...ModelLayer[]] = [add(first), ...more.map(add), ...(placing.far ?? []).map(add)];
  const renderer = context.renderer(placing.layers, []);
  /** The tasks the engine started, by request, each aborted if the engine cancels it */
  const inFlight = new Map<number, AbortController>();
  const abortAll = () => {
    inFlight.forEach((controller) => {
      controller.abort();
    });
    inFlight.clear();
  };
  /** What the worker answered, handed to the engine: what it placed, nothing for a missing tile */
  const answer = (request: number, response: BasemapResponse) => {
    if ('placed' in response) map.engine.placedArrived(request, response.placed);
    else if ('error' in response) map.engine.placedFailed(request, response.error);
    else map.engine.placedArrived(request, new BigUint64Array());
  };
  const host: PlacedTaskHost = {
    start: (request, input, [z = 0, x = 0, y = 0], urgent) => {
      const controller = new AbortController();
      // A view of the engine's memory: copied
      const copy = input.slice();

      inFlight.set(request, controller);
      renderer
        .then(({ key }) => {
          const priority = urgent ? 'auto' : 'low';

          return context.request(z, x, y, { type: 'place', key, z, x, y, input: copy, priority }, controller.signal);
        })
        .then((response) => {
          if (!controller.signal.aborted) answer(request, response);
        })
        .catch((error: unknown) => {
          if (!controller.signal.aborted) map.engine.placedFailed(request, String(error));
        })
        .finally(() => {
          if (inFlight.get(request) === controller) inFlight.delete(request);
        });
    },
    cancel: (request) => {
      inFlight.get(request)?.abort();
      inFlight.delete(request);
    },
  };
  /** The engine's layer of placed things over the model layers, once the worker has the style layers (and again in a
   * new engine after a device loss, which made the model layers again) */
  const start = async () => {
    const { maxzoom, layers: list } = await renderer;

    if (context.destroyed() || layers.some((l) => l.id < 0)) return;
    abortAll();

    const options = { ...placing.options(list), models: placing.models.length, level: maxzoom };

    map.engine.addPlaced(
      Uint32Array.from(layers, (l) => l.id),
      JSON.stringify(options),
      host,
    );
  };
  const restored = ({ restored }: { restored: boolean }) => {
    if (restored) start().catch(() => undefined);
  };

  layers[0].companions.push(...layers.slice(1));
  context.layers.push(...layers);
  // Reported by the style's `ready`
  start().catch(() => undefined);

  const stopFollowing = map.on('gpulost', restored);

  context.stopWith(layers[0], () => {
    stopFollowing();
    abortAll();
  });

  return layers[0];
};

/** The trees' layers: broadleaved in full (the one returned, holding the others), conifers, then both simplified far
 * away; with a model of the
 * page's (`url`, `data`), that one alone, every tree in full */
export const trees = (context: VectorTilesContext, options: TreesOptions = {}): ModelLayer => {
  const engine = loadedEngine();
  const {
    layers = (l: StyleLayer) => engine.isWoodland(l.type, l['source-layer'] ?? '', l.id),
    spacing = (l: StyleLayer) => engine.treeSpacing(l['source-layer'] ?? '', l.id),
    minZoom = STREET_ZOOM,
    maxTiles = 9,
    maxTrees = 30000,
    maxInstances = 25000,
    colors,
  } = options;
  const own = options.url !== undefined ? { url: options.url } : options.data && { data: options.data };

  return placed(context, {
    models: own ? [own] : [treeModel(false, false, colors), treeModel(true, false, colors)],
    ...(!own && { far: [treeModel(false, true, colors), treeModel(true, true, colors)] }),
    layers: (l) => l.type === 'fill' && layers(l),
    options: (list) => ({
      trees: { spacing: list.map((l) => (typeof spacing === 'number' ? spacing : spacing(l))), max: maxTrees },
      ...(!own && { far: FAR_TREES }),
      near: TREES_NEAR,
      minZoom,
      maxTiles,
      maxInstances,
    }),
    before: options.before,
  });
};

/** The street lamps' layer, their heads lit at night */
export const lamps = (context: VectorTilesContext, options: LampsOptions = {}): ModelLayer => {
  const {
    layers = isStreet,
    spacing = 30,
    minZoom = 16,
    maxTiles = 9,
    maxLamps = 20000,
    maxInstances = 15000,
    light = '#ffd9a0',
  } = options;
  const layer = placed(context, {
    models: [{ builtIn: 'lamp' }],
    layers: (l) => l.type === 'line' && layers(l),
    options: () => ({ lamps: { spacing, max: maxLamps }, near: LAMPS_NEAR, minZoom, maxTiles, maxInstances }),
    before: options.before,
  });

  layer.setGlow({ from: loadedEngine().lampHead(), color: light });

  return layer;
};

/** The layers of the street furniture, a kind each (`FURNITURE`'s order): the first holds the others */
export const furniture = (context: VectorTilesContext, options: FurnitureOptions = {}): ModelLayer => {
  const { minZoom = 16.5, maxTiles = 9, maxObjects = 20000, maxInstances = 12000 } = options;
  const [shelter, ...others] = FURNITURE.map((kind) => ({ builtIn: kind }));

  return placed(context, {
    models: [shelter ?? { builtIn: 'shelter' }, ...others],
    // The source of the style's buildings and streets: OpenMapTiles' layers read from its tiles
    layers: (l) => l.type === 'line' || l.type === 'fill',
    options: () => ({ furniture: { max: maxObjects }, near: FURNITURE_NEAR, minZoom, maxTiles, maxInstances }),
    before: options.before,
  });
};
