/**
 * Where the trees of a vector map grow and how (the page's layers and the workers alike): the style layers they grow
 * on by default and how far apart, the share of conifers in a wood from its data, the height of their models.
 */

import type { Value } from '../data/mvt.ts';
import type { StyleLayer } from '../style/vectorstyle.ts';

/** The models' heights (metres): a tree's height from its data scales them by it */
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

/**
 * The share of conifers in a wood from its properties: OpenStreetMap's `leaf_type` (needleleaved, broadleaved,
 * mixed), PLAN IGN's `nature` (« conifères », « feuillus », « mixte »); without them, OpenMapTiles' forests a third
 * conifers and its other woods some, the grass of parks none
 */
export const coniferShare = (properties: Record<string, Value>): number => {
  const leaf = properties.leaf_type;
  const nature = typeof properties.nature === 'string' ? properties.nature : '';

  if (leaf === 'needleleaved' || /conif/i.test(nature)) return 1;
  if (leaf === 'broadleaved' || /feuillu/i.test(nature)) return 0;
  if (leaf === 'mixed' || /mixte/i.test(nature)) return 0.5;
  if (properties.class === 'wood') return properties.subclass === 'forest' ? 0.35 : 0.15;

  return 0;
};
