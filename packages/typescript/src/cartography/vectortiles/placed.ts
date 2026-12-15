/**
 * Things placed by the workers in a vector basemap's tiles around the view (trees, street lamps, street furniture),
 * each kind one instanced model layer: all of them near the ground under the camera, fewer and fewer past it (a
 * simplified model there when the kind has one), the tiles following the view.
 */

import type { ModelLayer, ModelOptions } from '../../city/models.api.ts';
import { PLACED_KIND, PLACED_NUMBERS, PLACED_RANK } from '../../city/placed.ts';
import type { BasemapResponse, BasemapWork, Priority } from '../../decoding/basemap/protocol.ts';
import type { Layer } from '../../layers/layers.ts';
import type { GeoMap } from '../../map.ts';
import type { StyleLayer } from '../../style/vectorstyle.ts';
import { EARTH_METRES, METRES_PER_DEGREE, RAD } from '../../util/geo.ts';
import type { VectorTilesContext } from './context.ts';
import { TileRequests } from './requests.ts';
import { nearPriority, tileKey, tilesAround } from './tiles.ts';

/** The engine's vertical field of view (radians, `camera::FOV`): where the camera stands behind the view's center */
const FOV = 0.6435011087932844;

/** While the camera moves, the things chosen again once it has gone this share of the near radius (or turned or
 * zoomed as much): going through the tiles' things at every frame of a drag would hold the main thread */
const RESEND_SHARE = 0.05;

/** A model: a glTF binary's URL or bytes, or one isard makes */
type Model = Pick<ModelOptions, 'url' | 'data' | 'builtIn' | 'colors'>;

interface PlacedOptions {
  /** A model per kind (`PLACED_KIND`); a kind past them drawn with the first */
  models: [Model, ...Model[]];
  /** Past `near`, the kinds' simplified models (as many), drawn `density` times as densely as the full ones would
   * be, at most `instances` times `maxInstances` */
  far?: { models: Model[]; density: number; instances: number };
  /** The style layers the renderer sends the workers (the tiles' source and its levels) */
  layers: (layer: StyleLayer) => boolean;
  /** The work asked of the worker of a tile (`layers`: the renderer's), and the things in its answer */
  work: (key: string, z: number, x: number, y: number, priority: Priority, layers: StyleLayer[]) => BasemapWork;
  read: (response: BasemapResponse) => Float64Array | undefined;
  /** Metres around the ground under the camera where every one is drawn at a zoom (twice as far a zoom level out) */
  near: [metres: number, zoom: number];
  minZoom: number;
  maxTiles: number;
  /** Things drawn at most, all kinds together (and `far.instances` times as many simplified) */
  maxInstances: number;
  before?: Layer;
}

/** The ground under the camera: east and north metres from the view's center, and its distance from it (the camera
 * stands behind the center of a tilted view, `FOV` its field of view). The camera's own scale at the center (512
 * pixels a tile), not the ground's under it (`metersPerPixel`): the things chosen the same before and after the relief
 * there has come */
const groundUnderCamera = (map: GeoMap): [east: number, north: number, distance: number] => {
  const { center, zoom, pitch, bearing } = map.getCamera();
  const metresPerPixel = (EARTH_METRES * Math.cos(center[1] * RAD)) / (512 * 2 ** zoom);
  const back = ((0.5 * map.getCanvas().clientHeight) / Math.tan(FOV / 2)) * Math.sin(pitch * RAD) * metresPerPixel;

  return [-back * Math.sin(bearing * RAD), -back * Math.cos(bearing * RAD), back];
};

/** What follows the camera as it moves: `send` called again once it has gone `RESEND_SHARE` of `radius` metres (or
 * turned or zoomed as much), not at every frame of a drag */
const followWhenMoved = (map: GeoMap, radius: (zoom: number) => number, send: () => void): (() => void) => {
  /** The view of the last call: center (metres), zoom, bearing, pitch */
  let sent: [number, number, number, number, number] | undefined;

  return () => {
    const { center, zoom, bearing, pitch } = map.getCamera();
    const [x, y] = [center[0] * METRES_PER_DEGREE * Math.cos(center[1] * RAD), center[1] * METRES_PER_DEGREE];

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

/** The layers of the things placed: one per kind, then one per kind's simplified model; the first holds the others
 * (`Layer.companions`) */
export const placed = (context: VectorTilesContext, options: PlacedOptions): [ModelLayer, ...ModelLayer[]] => {
  const { map } = context;
  const { models, far, minZoom, maxTiles, maxInstances } = options;
  const add = (model: Model) =>
    map.addModels({ ...model, instances: [], ...(options.before ? { before: options.before } : {}) });
  const [model, ...more] = models;
  const layers: [ModelLayer, ...ModelLayer[]] = [add(model), ...more.map(add), ...(far?.models ?? []).map(add)];
  const renderer = context.renderer(options.layers, []);
  const radius = (zoom: number) => options.near[0] * 2 ** (options.near[1] - zoom);

  renderer.catch(() => undefined);
  layers[0].companions.push(...layers.slice(1));
  context.layers.push(...layers);

  const requests = new TileRequests();
  const found = new Map<string, Float64Array>();
  /** The things drawn: all of them near the ground under the camera; past it those of a rank under `density` (near /
   * distance)², simplified; at most `maxInstances` near, `far.instances` times as many past (beyond, the rank kept
   * lowered in proportion: no sort) */
  const send = () => {
    const { center, zoom } = map.getCamera();
    const cos = Math.cos(center[1] * RAD);
    const [ex, ey, back] = groundUnderCamera(map);
    const near = radius(zoom) + back;
    const density = far?.density ?? 1;
    /** Each thing that may be drawn: in full (near, or every one without simplified models) or simplified, with its
     * score (the lowest kept first) */
    const visit = (each: (t: Float64Array, at: number, full: boolean, score: number) => void) => {
      found.forEach((t) => {
        for (let at = 0; at < t.length; at += PLACED_NUMBERS) {
          const dx = ((t[at] ?? 0) - center[0]) * METRES_PER_DEGREE * cos - ex;
          const dy = ((t[at + 1] ?? 0) - center[1]) * METRES_PER_DEGREE - ey;
          const distance = (dx * dx + dy * dy) / (near * near);
          const rank = t[at + PLACED_RANK] ?? 0;

          if (distance <= 1) each(t, at, true, rank);
          else if (rank * (distance / density) < 1) each(t, at, !far, rank * (distance / density));
        }
      });
    };
    let [fullCount, farCount] = [0, 0];

    visit((_, __, full) => {
      if (full) fullCount += 1;
      else farCount += 1;
    });

    const limits = [
      Math.min(1, maxInstances / Math.max(fullCount, 1)),
      Math.min(1, (maxInstances * (far?.instances ?? 1)) / Math.max(farCount, 1)),
    ];
    // The engine's numbers: longitude, latitude, altitude, heading, pitch, roll, scale
    const out: number[][] = layers.map(() => []);

    visit((t, at, full, score) => {
      if (score >= (limits[full ? 0 : 1] ?? 1)) return;

      const kind = t[at + PLACED_KIND] ?? 0;
      const k = (full ? 0 : models.length) + (kind < models.length ? kind : 0);

      out[k]?.push(t[at] ?? 0, t[at + 1] ?? 0, 0, t[at + 3] ?? 0, 0, 0, t[at + 2] ?? 1);
    });
    layers.forEach((layer, k) => {
      layer.setInstances(Float64Array.from(out[k] ?? []));
    });
  };
  const update = async () => {
    if (context.destroyed()) return;

    const { key, maxzoom: z, layers: list } = await renderer;
    const camera = map.getCamera();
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
    // Dense around the new center
    send();
    wanted.forEach(([x, y], index) => {
      const k = tileKey(z, x, y);

      if (requests.has(k)) return;
      // Its failures handled by `ask`: none left unhandled
      void requests.ask(
        k,
        (signal) => context.request(z, x, y, options.work(key, z, x, y, nearPriority(index), list), signal),
        (r) => {
          const things = options.read(r);

          if (!things) return;
          found.set(k, things);
          send();
        },
      );
    });
  };

  // While the camera moves, the things drawn follow it (dense near it), chosen again once it has gone far enough
  context.followView(layers[0], update, requests, followWhenMoved(map, radius, send));

  return layers;
};
