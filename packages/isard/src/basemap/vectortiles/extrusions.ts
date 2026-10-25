/** The extrusions of a vector basemap (`VectorTiles.extrusions`): its buildings raised, tile by tile around the view */

import type { ExtrusionLayer, ExtrusionOptions } from '../../layers/extrusions.ts';
import { isRecord } from '../../util/guards.ts';
import type { RoofMode } from '../../workers/basemap/geometry.ts';
import type { BasemapWork, TilePolygons } from '../../workers/basemap.worker.ts';
import type { StyleLayer } from '../vectorstyle.ts';
import type { VectorTilesContext } from './context.ts';
import { TileRequests } from './requests.ts';
import { isBuildings, isPolygonLayer } from './style.ts';
import { MAX_TILES, nearPriority, STREET_ZOOM, tileKey, tilesAround } from './tiles.ts';

/** The options of `VectorTiles.extrusions` */
export type VectorExtrusionOptions<P> = Omit<ExtrusionOptions<P>, 'data'> & {
  layers?: (layer: StyleLayer) => boolean;
  minZoom?: number;
  maxTiles?: number;
  /** The roofs, as `vectors()` makes them: from the tiles' data (`roof:shape`, `roof:height`; flat without),
   * generated where they have none, or flat (the default, unless `roof` is given) */
  roofs?: RoofMode;
};

/** The first of a feature's properties `names` it has */
const property = (p: unknown, names: readonly string[]): unknown =>
  isRecord(p) ? names.map((n) => p[n]).find((v) => v !== undefined) : undefined;

/** The roof style of a `RoofMode`: a feature's `roof:shape` (or `roof_shape`), else flat or generated; its
 * `roof:height` */
const roofStyle = <P>(mode: RoofMode): Pick<ExtrusionOptions<P>, 'roof' | 'roofHeight'> => {
  const fallback = mode === 'generated' ? 'generated' : 'flat';

  return {
    roof: (p) => {
      const shape = property(p, ['roof:shape', 'roof_shape']);

      return typeof shape === 'string' && shape !== 'generated' ? shape : fallback;
    },
    roofHeight: (p) => Number(property(p, ['roof:height', 'roof_height']) ?? Number.NaN),
  };
};

export const extrusions = <P = Record<string, unknown>>(
  context: VectorTilesContext,
  options: VectorExtrusionOptions<P> = {},
): ExtrusionLayer<P> => {
  const { map } = context;
  const { layers = isBuildings, minZoom = STREET_ZOOM, maxTiles = MAX_TILES, roofs = 'flat', ...style } = options;
  const layer = map.addExtrusions<P>(roofs === 'flat' ? style : { ...roofStyle<P>(roofs), ...style });
  const renderer = context.renderer(isPolygonLayer(layers), []);

  renderer.catch(() => undefined);
  context.layers.push(layer);

  /** The tiles held or asked for, by key */
  const requests = new TileRequests();
  const update = async () => {
    if (context.destroyed()) return;

    const { key, maxzoom } = await renderer;
    const camera = map.getCamera();
    const z = maxzoom;
    const wanted = camera.zoom < minZoom ? [] : tilesAround(map, camera, z, maxTiles);
    const keys = new Set(wanted.map(([x, y]) => tileKey(z, x, y)));

    // Out of view: dropped, or no longer asked for
    requests.keys().forEach((k) => {
      if (keys.has(k)) return;
      requests.drop(k);
      layer.removeTile(k);
    });
    wanted.forEach(([x, y], index) => {
      const k = tileKey(z, x, y);

      if (requests.has(k)) return;

      const work: BasemapWork = { type: 'polygons', key, z, x, y, priority: nearPriority(index) };

      requests.ask(
        k,
        (signal) => context.request(z, x, y, work, signal),
        (r) => {
          if (!('polygons' in r)) return;

          const tile: TilePolygons = r.polygons;

          // The features' properties as the style reads them
          layer.setTile(k, { arrays: tile.arrays, properties: tile.properties as P[] });
        },
      );
    });
  };
  context.followView(update, requests, update);

  return layer;
};
