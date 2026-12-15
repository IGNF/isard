/**
 * Where the trees of a vector map grow and how: the style layers they grow on by default and how far apart, the
 * height of their models (the share of conifers in a wood: `isard_layers::city::placed::trees::conifer_share`).
 */

import type { StyleLayer } from '../style/vectorstyle.ts';

/** The models' heights (metres), the built-in ones' (`BROADLEAVED_METRES`, `CONIFER_METRES`): a tree's height from its
 * data scales them by it */
export const TREE_METRES = { broadleaved: 10.2, conifer: 11 } as const;

/** Whether a style layer is OpenMapTiles' grass (the lawns of parks and gardens among it) */
const isGrass = (layer: StyleLayer): boolean => layer['source-layer'] === 'landcover' && /grass/i.test(layer.id);

/**
 * Whether trees grow on a style layer by default: the woods and forests of the style's fills (OpenMapTiles'
 * `landcover` wood, PLAN IGN's forests) and the grass of its parks and gardens; not the wooded relief of PLAN IGN,
 * which repeats its forests, nor OpenMapTiles' `park` layer (protected areas and historic sites: a river's banks
 * among them)
 */
export const isWoodland = (layer: StyleLayer): boolean =>
  layer.type === 'fill' &&
  layer['source-layer'] !== 'oro_relief' &&
  (/wood|forest|for[eê]t/i.test(layer.id) || isGrass(layer));

/** Default spacing of the trees of a layer (metres): close in woods and forests, apart on grass */
export const treeSpacing = (layer: StyleLayer): number => (isGrass(layer) ? 25 : 9);
