/** The street furniture of a vector basemap (`VectorTiles.furniture`): 3D models placed by the workers from its
 * points of interest of the street (bus shelters, waste baskets, post boxes, drinking fountains, bicycle racks), each
 * facing its street, and benches along the pedestrian streets and the parks' paths */

import { FURNITURE_MODELS } from '../../city/meshes/furniture.ts';
import type { ModelLayer } from '../../city/models.api.ts';
import { FURNITURE } from '../../city/placed.ts';
import type { Placement } from '../../types.ts';
import type { VectorTilesContext } from './context.ts';
import { placed } from './placed.ts';

/** Metres around the ground under the camera where every piece is drawn at zoom 17 (twice as far a zoom level out);
 * past them, fewer and fewer */
const FURNITURE_NEAR_METRES = 160;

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

/** The layers of the street furniture, a kind each (`FURNITURE`'s order: shelters, bins, post boxes, fountains, racks,
 * benches): the first holds the others (`Layer.companions`) */
export const furniture = (context: VectorTilesContext, options: FurnitureOptions = {}): ModelLayer => {
  const { minZoom = 16.5, maxTiles = 9, maxObjects = 20000, maxInstances = 12000 } = options;
  const model = (kind: (typeof FURNITURE)[number]) => ({ data: FURNITURE_MODELS[kind]() });
  const [layer] = placed(context, {
    // A model per kind, in the workers' order
    models: [model(FURNITURE[0]), ...FURNITURE.slice(1).map(model)],
    // The source of the style's buildings and streets: OpenMapTiles' layers read from its tiles
    layers: (l) => l.type === 'line' || l.type === 'fill',
    work: (key, z, x, y, priority) => ({ type: 'furniture', key, z, x, y, maxObjects, priority }),
    read: (r) => ('furniture' in r ? r.furniture : undefined),
    near: [FURNITURE_NEAR_METRES, 17],
    minZoom,
    maxTiles,
    maxInstances,
    ...(options.before && { before: options.before }),
  });

  return layer;
};
