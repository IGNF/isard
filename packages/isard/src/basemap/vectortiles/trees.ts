/** The trees of a vector basemap (`VectorTiles.trees`): 3D models scattered by the workers over its woods and grass */

import type { Layer, ModelLayer } from '../../layers/layers.ts';
import type { GeoMap } from '../../map.ts';
import type { BasemapWork } from '../../workers/basemap.worker.ts';
import { coniferModel, isWoodland, TREE_NUMBERS, type TreeColors, treeModel, treeSpacing } from '../trees.ts';
import type { StyleLayer } from '../vectorstyle.ts';
import type { VectorTilesContext } from './context.ts';
import { TileRequests } from './requests.ts';
import { nearPriority, STREET_ZOOM, tileKey, tilesAround } from './tiles.ts';

/** Metres around the view's center where every tree is drawn in full at zoom 16 (twice as far a zoom level out);
 * past them, simplified (`treeModel(…, true)`) */
const TREES_NEAR_METRES = 350;

/** The engine's vertical field of view (radians, `camera::FOV`): where the camera stands behind the view's center */
const FOV = 0.6435011087932844;

/** How much denser the simplified trees far away stay than the full ones would (four times fewer triangles each): a
 * tree twice as far kept as often */
const FAR_DENSITY = 4;

/** The simplified trees drawn at most, for so many full ones (`maxInstances`) */
const FAR_INSTANCES = 3;

/** While the camera moves, the trees chosen again once it has gone this share of the full trees' radius (or turned
 * or zoomed as much): going through the tiles' trees at every frame of a drag would hold the main thread */
const RESEND_SHARE = 0.05;

/** Metres in a degree of latitude (and of longitude at the equator), near enough for the trees' distances */
export const METRES_PER_DEGREE = 111320;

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

/** The ground under the camera: east and north metres from the view's center, and its distance from it (the camera
 * stands behind the center of a tilted view, `FOV` its field of view) */
export const groundUnderCamera = (map: GeoMap): [east: number, north: number, distance: number] => {
  const { pitch, bearing } = map.getCamera();
  const back =
    ((0.5 * map.getCanvas().clientHeight) / Math.tan(FOV / 2)) *
    Math.sin((pitch * Math.PI) / 180) *
    (map.metersPerPixel() ?? 0);

  return [-back * Math.sin((bearing * Math.PI) / 180), -back * Math.cos((bearing * Math.PI) / 180), back];
};

/** What follows the camera as it moves: `send` called again once it has gone `RESEND_SHARE` of `radius` metres (or
 * turned or zoomed as much), not at every frame of a drag */
export const followWhenMoved = (map: GeoMap, radius: (zoom: number) => number, send: () => void): (() => void) => {
  /** The view of the last call: center (metres), zoom, bearing, pitch */
  let sent: [number, number, number, number, number] | undefined;

  return () => {
    const { center, zoom, bearing, pitch } = map.getCamera();
    const [x, y] = [
      center[0] * METRES_PER_DEGREE * Math.cos((center[1] * Math.PI) / 180),
      center[1] * METRES_PER_DEGREE,
    ];

    if (
      sent &&
      Math.hypot(x - sent[0], y - sent[1]) < RESEND_SHARE * radius(zoom) &&
      Math.abs(zoom - sent[2]) < RESEND_SHARE &&
      Math.abs(bearing - sent[3]) < 45 * RESEND_SHARE &&
      Math.abs(pitch - sent[4]) < 45 * RESEND_SHARE
    )
      return;
    sent = [x, y, zoom, bearing, pitch];
    send();
  };
};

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
  const add = (data: Uint8Array<ArrayBuffer>) => map.addModels({ data, instances: [], ...before });
  // The other kinds and the simplified trees far away on layers of their own, with it: conifers near, the broadleaved
  // and the conifers far away (a model of the page's: every tree, in full)
  const others = own
    ? undefined
    : {
        conifers: add(coniferModel(options.colors)),
        farBroadleaved: add(treeModel(options.colors, true)),
        farConifers: add(coniferModel(options.colors, true)),
      };

  if (others) layer.companions.push(others.conifers, others.farBroadleaved, others.farConifers);
  const renderer = context.renderer((l) => l.type === 'fill' && layers(l), []);

  renderer.catch(() => undefined);
  context.layers.push(layer);

  /** The tiles held or asked for, by key, and the trees of those that came */
  const requests = new TileRequests();
  const found = new Map<string, Float64Array>();
  /** The trees drawn to the engine (longitude, latitude, altitude, heading, pitch, roll, scale each): all of them in
   * full near the camera (as far as `TREES_NEAR_METRES` past the view's center), at most `maxInstances`; past `near`
   * metres, simplified, those of a rank under
   * `FAR_DENSITY` (near / distance)², at most `FAR_INSTANCES` times as many (a model of the page's: thinned as the
   * full ones would be, none simplified) */
  const send = () => {
    const { center, zoom } = map.getCamera();
    const cos = Math.cos((center[1] * Math.PI) / 180);
    // The trees near the ground under the camera in full, as far as some way past the center
    const [ex, ey, back] = groundUnderCamera(map);
    const near = TREES_NEAR_METRES * 2 ** (16 - zoom) + back;
    const density = others ? FAR_DENSITY : 1;
    /** Each tree of the tiles that may be drawn: in full (near, or every one with a model of the page's) or
     * simplified, with its score (the lowest kept first) */
    const visit = (each: (t: Float64Array, i: number, full: boolean, score: number) => void) => {
      found.forEach((t) => {
        for (let i = 0; i < t.length / TREE_NUMBERS; i += 1) {
          const dx = ((t[i * TREE_NUMBERS] ?? 0) - center[0]) * METRES_PER_DEGREE * cos - ex;
          const dy = ((t[i * TREE_NUMBERS + 1] ?? 0) - center[1]) * METRES_PER_DEGREE - ey;
          const distance = (dx * dx + dy * dy) / (near * near);
          const rank = t[i * TREE_NUMBERS + 4] ?? 0;

          if (distance <= 1) each(t, i, true, rank);
          else if (rank * (distance / density) < 1) each(t, i, !others, rank * (distance / density));
        }
      });
    };
    // How many would be drawn: past a cap, the score kept lowered in proportion (the ranks are even, no sort needed)
    let [fullCount, farCount] = [0, 0];

    visit((_, __, full) => {
      if (full) fullCount += 1;
      else farCount += 1;
    });

    const limits = [
      Math.min(1, maxInstances / Math.max(fullCount, 1)),
      Math.min(1, (maxInstances * FAR_INSTANCES) / Math.max(farCount, 1)),
    ];
    // The engine's numbers (longitude, latitude, altitude, heading, pitch, roll, scale): broadleaved and conifers in
    // full, then simplified
    const out: number[][] = [[], [], [], []];

    visit((t, i, full, score) => {
      if (score >= (limits[full ? 0 : 1] ?? 1)) return;

      const at = i * TREE_NUMBERS;
      const conifer = others && t[at + 5] === 1 ? 1 : 0;

      out[(full ? 0 : 2) + conifer]?.push(t[at] ?? 0, t[at + 1] ?? 0, 0, t[at + 3] ?? 0, 0, 0, t[at + 2] ?? 1);
    });

    const none = new Float64Array();
    const [broadleaved = none, conifers = none, farBroadleaved = none, farConifers = none] = out.map((o) =>
      Float64Array.from(o),
    );

    layer.setInstanceNumbers(broadleaved);
    if (others) {
      others.conifers.setInstanceNumbers(conifers);
      others.farBroadleaved.setInstanceNumbers(farBroadleaved);
      others.farConifers.setInstanceNumbers(farConifers);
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
  // While the camera moves, the trees drawn follow it (dense near it), chosen again once it has gone far enough
  const follow = followWhenMoved(map, (zoom) => TREES_NEAR_METRES * 2 ** (16 - zoom), send);

  context.followView(update, requests, follow);

  return layer;
};
