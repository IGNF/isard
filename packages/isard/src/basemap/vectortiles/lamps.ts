/** The street lamps of a vector basemap (`VectorTiles.lamps`): 3D models placed by the workers along its streets, lit at
 * night */

import type { Layer, ModelLayer } from '../../layers/layers.ts';
import type { BasemapWork } from '../../workers/basemap.worker.ts';
import { LAMP_HEAD, lampModel } from '../furniture.ts';
import { TREE_NUMBERS } from '../trees.ts';
import type { StyleLayer } from '../vectorstyle.ts';
import type { VectorTilesContext } from './context.ts';
import { TileRequests } from './requests.ts';
import { nearPriority, tileKey, tilesAround } from './tiles.ts';
import { followWhenMoved, groundUnderCamera, METRES_PER_DEGREE } from './trees.ts';
import { isStreet } from './vectors.ts';

/** Metres around the ground under the camera where every lamp is drawn at zoom 17 (twice as far a zoom level out);
 * past them, fewer and fewer */
const LAMPS_NEAR_METRES = 250;

/** The options of `VectorTiles.lamps` */
export interface LampsOptions {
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
  before?: Layer;
}

export const lamps = (context: VectorTilesContext, options: LampsOptions = {}): ModelLayer => {
  const { map } = context;
  const {
    layers = isStreet,
    spacing = 30,
    minZoom = 16,
    maxTiles = 9,
    maxLamps = 20000,
    maxInstances = 15000,
    light = '#ffd9a0',
  } = options;
  const layer = map.addModels({
    data: lampModel(),
    instances: [],
    ...(options.before ? { before: options.before } : {}),
  });
  const renderer = context.renderer((l) => l.type === 'line' && layers(l), []);

  layer.setGlow(LAMP_HEAD, light);
  renderer.catch(() => undefined);
  context.layers.push(layer);

  const requests = new TileRequests();
  const found = new Map<string, Float64Array>();
  /** The lamps drawn: all of them near the ground under the camera, past it those of a rank under (near / distance)²,
   * at most `maxInstances` (past it, the rank kept lowered in proportion: no sort) */
  const send = () => {
    const { center, zoom } = map.getCamera();
    const cos = Math.cos((center[1] * Math.PI) / 180);
    const [ex, ey, back] = groundUnderCamera(map);
    const near = LAMPS_NEAR_METRES * 2 ** (17 - zoom) + back;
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
    const out: number[] = [];

    each((t, i, score) => {
      const at = i * TREE_NUMBERS;

      if (score < limit) out.push(t[at] ?? 0, t[at + 1] ?? 0, 0, t[at + 3] ?? 0, 0, 0, t[at + 2] ?? 1);
    });
    layer.setInstanceNumbers(Float64Array.from(out));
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

      const work: BasemapWork = { type: 'lamps', key, z, x, y, spacing, maxLamps, priority: nearPriority(index) };

      requests.ask(
        k,
        (signal) => context.request(z, x, y, work, signal),
        (r) => {
          if (!('lamps' in r)) return;
          found.set(k, r.lamps);
          send();
        },
      );
    });
  };

  context.followView(
    update,
    requests,
    followWhenMoved(map, (zoom) => LAMPS_NEAR_METRES * 2 ** (17 - zoom), send),
  );

  return layer;
};
