/** The trees of a vector basemap (`VectorTiles.trees`): 3D models scattered by the workers over its woods and grass */

import { coniferModel, type TreeColors, treeModel } from '../../city/meshes/trees.ts';
import type { ModelLayer } from '../../city/models.api.ts';
import { isWoodland, treeSpacing } from '../../city/woods.ts';
import type { StyleLayer } from '../../style/vectorstyle.ts';
import type { Placement } from '../../types.ts';
import type { VectorTilesContext } from './context.ts';
import { placed } from './placed.ts';
import { STREET_ZOOM } from './tiles.ts';

/** Metres around the view's center where every tree is drawn in full at zoom 16 (twice as far a zoom level out);
 * past them, simplified (`treeModel(…, true)`) */
const TREES_NEAR_METRES = 350;

/** How much denser the simplified trees far away stay than the full ones would (four times fewer triangles each): a
 * tree twice as far kept as often */
const FAR_DENSITY = 4;

/** The simplified trees drawn at most, for so many full ones (`maxInstances`) */
const FAR_INSTANCES = 3;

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

/** The trees' layers: broadleaved in full (the one returned, holding the others), conifers, then both simplified far
 * away; with a model of the page's (`url`, `data`), that one alone, every tree in full */
export const trees = (context: VectorTilesContext, options: TreesOptions = {}): ModelLayer => {
  const {
    layers = isWoodland,
    spacing = treeSpacing,
    minZoom = STREET_ZOOM,
    maxTiles = 9,
    maxTrees = 30000,
    maxInstances = 25000,
    colors,
  } = options;
  const own = options.url !== undefined ? { url: options.url } : options.data && { data: options.data };
  const [layer] = placed(context, {
    models: own ? [own] : [{ data: treeModel(colors) }, { data: coniferModel(colors) }],
    ...(!own && {
      far: {
        models: [{ data: treeModel(colors, true) }, { data: coniferModel(colors, true) }],
        density: FAR_DENSITY,
        instances: FAR_INSTANCES,
      },
    }),
    layers: (l) => l.type === 'fill' && layers(l),
    work: (key, z, x, y, priority, list) => ({
      type: 'trees',
      key,
      z,
      x,
      y,
      spacing: list.map((l) => (typeof spacing === 'number' ? spacing : spacing(l))),
      maxTrees,
      priority,
    }),
    read: (r) => ('trees' in r ? r.trees : undefined),
    near: [TREES_NEAR_METRES, 16],
    minZoom,
    maxTiles,
    maxInstances,
    ...(options.before && { before: options.before }),
  });

  return layer;
};
