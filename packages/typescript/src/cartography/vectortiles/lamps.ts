/** The street lamps of a vector basemap (`VectorTiles.lamps`): 3D models placed by the workers along its streets, lit at
 * night */

import type { ModelLayer } from '../../city/models.api.ts';
import type { StyleLayer } from '../../style/vectorstyle.ts';
import type { Placement } from '../../types.ts';
import { isStreet } from './companions.ts';
import type { VectorTilesContext } from './context.ts';
import { placed } from './placed.ts';

/** Metres from a lamp's foot to its head, the part lit at night (the built-in `lamp`'s,
 * `isard_layers::city::placed::models::LAMP_HEAD`) */
const LAMP_HEAD = 4.6;

/** Metres around the ground under the camera where every lamp is drawn at zoom 17 (twice as far a zoom level out);
 * past them, fewer and fewer */
const LAMPS_NEAR_METRES = 250;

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
  const [layer] = placed(context, {
    models: [{ builtIn: 'lamp' }],
    layers: (l) => l.type === 'line' && layers(l),
    work: (key, z, x, y, priority) => ({ type: 'lamps', key, z, x, y, spacing, maxLamps, priority }),
    read: (r) => ('lamps' in r ? r.lamps : undefined),
    near: [LAMPS_NEAR_METRES, 17],
    minZoom,
    maxTiles,
    maxInstances,
    ...(options.before && { before: options.before }),
  });

  layer.setGlow(light === undefined ? undefined : { from: LAMP_HEAD, color: light });

  return layer;
};
