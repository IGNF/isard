/** The trees of a vector basemap (`VectorTiles.trees`): 3D models scattered by the workers over its woods and grass */

import type { Layer, ModelLayer } from '../../layers/layers.ts';
import type { BasemapWork } from '../../workers/basemap.worker.ts';
import { coniferModel, isWoodland, TREE_NUMBERS, type TreeColors, treeModel, treeSpacing } from '../trees.ts';
import type { StyleLayer } from '../vectorstyle.ts';
import type { VectorTilesContext } from './context.ts';
import { TileRequests } from './requests.ts';
import { nearPriority, STREET_ZOOM, tileKey, tilesAround } from './tiles.ts';

/** Metres around the view's center where every tree is drawn at zoom 16 (twice as far a zoom level out) */
const TREES_NEAR_METRES = 350;

/** Metres in a degree of latitude (and of longitude at the equator), near enough for the trees' distances */
const METRES_PER_DEGREE = 111320;

/** The options of `VectorTiles.trees` */
export interface TreesOptions {
  layers?: (layer: StyleLayer) => boolean;
  spacing?: number | ((layer: StyleLayer) => number);
  minZoom?: number;
  maxTiles?: number;
  maxTrees?: number;
  maxInstances?: number;
  colors?: Partial<TreeColors>;
  url?: string;
  data?: ArrayBuffer | ArrayBufferView<ArrayBuffer>;
  before?: Layer;
}

export const trees = (context: VectorTilesContext, options: TreesOptions = {}): ModelLayer => {
  const { map } = context;
  const {
    layers = isWoodland,
    spacing = treeSpacing,
    minZoom = STREET_ZOOM,
    maxTiles = 9,
    maxTrees = 30000,
    maxInstances = 25000,
  } = options;
  const own = options.url !== undefined || options.data !== undefined;
  const model = options.url ? { url: options.url } : { data: options.data ?? treeModel(options.colors) };
  const before = options.before ? { before: options.before } : {};
  const layer = map.addModels({ ...model, instances: [], ...before });
  // The conifers on a layer of their own, with it (a model of the page's: every tree)
  const conifers = own ? undefined : map.addModels({ data: coniferModel(options.colors), instances: [], ...before });

  if (conifers) layer.companions.push(conifers);
  const renderer = context.renderer((l) => l.type === 'fill' && layers(l), []);

  renderer.catch(() => undefined);
  context.layers.push(layer);

  /** The tiles held or asked for, by key, and the trees of those that came */
  const requests = new TileRequests();
  const found = new Map<string, Float64Array>();
  /** The trees drawn to the engine (longitude, latitude, altitude, heading, pitch, roll, scale each): all of them
   * near the view's center, past `near` metres those of a rank under (near / distance)², at most `maxInstances` */
  const send = () => {
    const { center, zoom } = map.getCamera();
    const near = TREES_NEAR_METRES * 2 ** (16 - zoom);
    const cos = Math.cos((center[1] * Math.PI) / 180);
    const chosen: [score: number, tile: Float64Array, i: number][] = [];

    found.forEach((t) => {
      for (let i = 0; i < t.length / TREE_NUMBERS; i += 1) {
        const dx = ((t[i * TREE_NUMBERS] ?? 0) - center[0]) * METRES_PER_DEGREE * cos;
        const dy = ((t[i * TREE_NUMBERS + 1] ?? 0) - center[1]) * METRES_PER_DEGREE;
        const far = (dx * dx + dy * dy) / (near * near);
        const score = (t[i * TREE_NUMBERS + 4] ?? 0) * Math.max(1, far);

        if (score < 1) chosen.push([score, t, i]);
      }
    });
    if (chosen.length > maxInstances) chosen.sort((a, b) => a[0] - b[0]).splice(maxInstances);

    // The engine's numbers of trees: longitude, latitude, altitude, heading, pitch, roll, scale each
    const numbers = (of: typeof chosen): Float64Array => {
      const out = new Float64Array(of.length * 7);

      of.forEach(([, t, i], k) => {
        const at = i * TREE_NUMBERS;

        out.set([t[at] ?? 0, t[at + 1] ?? 0, 0, t[at + 3] ?? 0, 0, 0, t[at + 2] ?? 1], k * 7);
      });

      return out;
    };
    const conifer = ([, t, i]: (typeof chosen)[number]) => (t[i * TREE_NUMBERS + 5] ?? 0) === 1;

    if (conifers) {
      layer.setInstanceNumbers(numbers(chosen.filter((c) => !conifer(c))));
      conifers.setInstanceNumbers(numbers(chosen.filter(conifer)));
    } else {
      layer.setInstanceNumbers(numbers(chosen));
    }
  };
  const update = async () => {
    if (context.destroyed()) return;

    const { key, maxzoom, layers: list } = await renderer;
    const camera = map.getCamera();
    const z = maxzoom;
    const wanted = camera.zoom < minZoom ? [] : tilesAround(map, camera, z, maxTiles);
    const keys = new Set(wanted.map(([x, y]) => tileKey(z, x, y)));
    const metres = list.map((l) => (typeof spacing === 'number' ? spacing : spacing(l)));
    const dropped = requests.keys().filter((k) => !keys.has(k));

    // Out of view: dropped, or no longer asked for
    dropped.forEach((k) => {
      requests.drop(k);
      found.delete(k);
    });
    // Dense around the new center
    send();
    wanted.forEach(([x, y], index) => {
      const k = tileKey(z, x, y);

      if (requests.has(k)) return;

      const work: BasemapWork = {
        type: 'trees',
        key,
        z,
        x,
        y,
        spacing: metres,
        maxTrees,
        priority: nearPriority(index),
      };

      requests.ask(
        k,
        (signal) => context.request(z, x, y, work, signal),
        (r) => {
          if (!('trees' in r)) return;
          found.set(k, r.trees);
          send();
        },
      );
    });
  };
  // While the camera moves, the trees drawn follow its center (dense near it)
  context.followView(update, requests, send);

  return layer;
};
