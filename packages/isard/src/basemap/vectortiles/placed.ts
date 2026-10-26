/**
 * Things placed by the workers in a vector basemap's tiles around the view (street lamps, street furniture), each kind
 * one instanced model layer: all of them near the ground under the camera, fewer and fewer past it, the tiles
 * following the view.
 */

import type { Layer, ModelLayer } from '../../layers/layers.ts';
import type { BasemapResponse, BasemapWork, Priority } from '../../workers/basemap.worker.ts';
import { TREE_NUMBERS } from '../trees.ts';
import type { StyleLayer } from '../vectorstyle.ts';
import type { VectorTilesContext } from './context.ts';
import { TileRequests } from './requests.ts';
import { nearPriority, tileKey, tilesAround } from './tiles.ts';
import { followWhenMoved, groundUnderCamera, METRES_PER_DEGREE } from './trees.ts';

export interface PlacedOptions {
  /** A model per kind (`TREE_NUMBERS`' kind): its glTF binary */
  models: [Uint8Array<ArrayBuffer>, ...Uint8Array<ArrayBuffer>[]];
  /** The style layers the renderer sends the workers (the tiles' source and its levels) */
  layers: (layer: StyleLayer) => boolean;
  /** The work asked of the worker of a tile, and the things in its answer */
  work: (key: string, z: number, x: number, y: number, priority: Priority) => BasemapWork;
  read: (response: BasemapResponse) => Float64Array | undefined;
  /** Metres around the ground under the camera where every one is drawn at zoom 17 (twice as far a zoom level out) */
  near: number;
  minZoom: number;
  maxTiles: number;
  /** Things drawn at most, all kinds together */
  maxInstances: number;
  before?: Layer;
}

/** The layers of the things placed, one per kind; the first holds the others (`Layer.companions`) */
export const placed = (context: VectorTilesContext, options: PlacedOptions): [ModelLayer, ...ModelLayer[]] => {
  const { map } = context;
  const { models, near: nearMetres, minZoom, maxTiles, maxInstances } = options;
  const add = (data: Uint8Array<ArrayBuffer>) =>
    map.addModels({ data, instances: [], ...(options.before ? { before: options.before } : {}) });
  const [model, ...more] = models;
  const layers: [ModelLayer, ...ModelLayer[]] = [add(model), ...more.map(add)];
  const renderer = context.renderer(options.layers, []);

  renderer.catch(() => undefined);
  layers[0].companions.push(...layers.slice(1));
  context.layers.push(...layers);

  const requests = new TileRequests();
  const found = new Map<string, Float64Array>();
  /** The things drawn: all of them near the ground under the camera, past it those of a rank under
   * (near / distance)², at most `maxInstances` (past it, the rank kept lowered in proportion: no sort) */
  const send = () => {
    const { center, zoom } = map.getCamera();
    const cos = Math.cos((center[1] * Math.PI) / 180);
    const [ex, ey, back] = groundUnderCamera(map);
    const near = nearMetres * 2 ** (17 - zoom) + back;
    const each = (keep: (t: Float64Array, i: number, score: number) => void) => {
      found.forEach((t) => {
        for (let i = 0; i < t.length / TREE_NUMBERS; i += 1) {
          const dx = ((t[i * TREE_NUMBERS] ?? 0) - center[0]) * METRES_PER_DEGREE * cos - ex;
          const dy = ((t[i * TREE_NUMBERS + 1] ?? 0) - center[1]) * METRES_PER_DEGREE - ey;
          const score = (t[i * TREE_NUMBERS + 4] ?? 0) * Math.max(1, (dx * dx + dy * dy) / (near * near));

          if (score < 1) keep(t, i, score);
        }
      });
    };
    let count = 0;

    each(() => {
      count += 1;
    });

    const limit = Math.min(1, maxInstances / Math.max(count, 1));
    const out: number[][] = layers.map(() => []);

    each((t, i, score) => {
      const at = i * TREE_NUMBERS;

      if (score < limit) {
        out[t[at + 5] ?? 0]?.push(t[at] ?? 0, t[at + 1] ?? 0, 0, t[at + 3] ?? 0, 0, 0, t[at + 2] ?? 1);
      }
    });
    layers.forEach((layer, k) => {
      layer.setInstanceNumbers(Float64Array.from(out[k] ?? []));
    });
  };
  const update = async () => {
    if (context.destroyed()) return;

    const { key, maxzoom } = await renderer;
    const camera = map.getCamera();
    const z = maxzoom;
    const wanted = camera.zoom < minZoom ? [] : tilesAround(map, camera, z, maxTiles);
    const keys = new Set(wanted.map(([x, y]) => tileKey(z, x, y)));

    // Out of view: dropped, or no longer asked for
    requests
      .keys()
      .filter((k) => !keys.has(k))
      .forEach((k) => {
        requests.drop(k);
        found.delete(k);
      });
    send();
    wanted.forEach(([x, y], index) => {
      const k = tileKey(z, x, y);

      if (requests.has(k)) return;
      requests.ask(
        k,
        (signal) => context.request(z, x, y, options.work(key, z, x, y, nearPriority(index)), signal),
        (r) => {
          const things = options.read(r);

          if (!things) return;
          found.set(k, things);
          send();
        },
      );
    });
  };

  context.followView(
    update,
    requests,
    followWhenMoved(map, (zoom) => nearMetres * 2 ** (17 - zoom), send),
  );

  return layers;
};
