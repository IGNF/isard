/**
 * Trees at the points of a source that has them (a city's open data of its street trees, OpenStreetMap's
 * `natural=tree`), as the basemap's trees are drawn: a broadleaved model and a conifer, each on a layer in one instanced
 * draw, scaled to the tree's height when the data gives it.
 */

import { type FeatureData, featuresOf, type Geometry, type Position, type Properties } from '../data/features.ts';
import type { ModelInstance } from '../types.api.ts';
import type { Placement } from '../types.ts';
import { isRecord } from '../util/guards.ts';
import { coniferModel, type TreeColors, treeModel } from './meshes/trees.ts';
import type { ModelLayer, ModelOptions } from './models.api.ts';
import { turned } from './placed.ts';
import { TREE_METRES } from './woods.ts';

/** The kind of a tree */
export type TreeKind = 'broadleaved' | 'conifer';

/** The options of `GeoMap.addTrees` */
export interface TreeOptions<P = Properties> extends Placement {
  /** Points (and multipoints): a tree at each */
  data: FeatureData<P>;
  /** A tree's kind (default: its `leaf_type`, else a conifer if its genus is one: `genre`, `genus` or `species`
   * starting with Pinus, Abies, Picea, Cedrus…) */
  kind?: (properties: P) => TreeKind;
  /** A tree's height, metres (default: its `height`, `hauteur` or `hauteurenm`, else 10) */
  height?: (properties: P) => number;
  colors?: Partial<TreeColors>;
}

/** The genera of conifers among street and park trees */
const CONIFERS =
  /^(pinus|abies|picea|cedrus|larix|taxus|pseudotsuga|cupressus|sequoia|sequoiadendron|metasequoia|thuja|juniperus|chamaecyparis|cryptomeria|tsuga|araucaria|taxodium|ginkgo)\b/i;

/** A tree's kind from its data: OpenStreetMap's `leaf_type`, else its genus */
export const treeKind = (properties: Properties): TreeKind => {
  if (properties.leaf_type === 'needleleaved') return 'conifer';
  if (properties.leaf_type === 'broadleaved') return 'broadleaved';

  const genus = [properties.genre, properties.genus, properties.species].find((v) => typeof v === 'string');

  return typeof genus === 'string' && CONIFERS.test(genus.trim()) ? 'conifer' : 'broadleaved';
};

/** A tree's height from its data (metres), 10 without */
const treeHeight = (properties: Properties): number => {
  const height = Number(properties.height ?? properties.hauteur ?? properties.hauteurenm ?? Number.NaN);

  return height > 0 ? height : 10;
};

/** The points of a geometry: a point's, a multipoint's, none of another */
const pointsOf = (geometry: Geometry | null): Position[] => {
  if (geometry?.type === 'Point') return [geometry.coordinates];

  return geometry?.type === 'MultiPoint' ? geometry.coordinates : [];
};

/** The broadleaved trees' layer (`addModels`: the map's), the conifers' with it (`Layer.companions`) */
export const addTrees = <P = Properties>(
  addModels: (options: ModelOptions) => ModelLayer,
  options: TreeOptions<P>,
): ModelLayer => {
  const kindOf = options.kind ?? ((p: P) => treeKind(isRecord(p) ? p : {}));
  const heightOf = options.height ?? ((p: P) => treeHeight(isRecord(p) ? p : {}));
  const instances: Record<TreeKind, ModelInstance[]> = { broadleaved: [], conifer: [] };

  featuresOf(options.data).forEach((f, i) => {
    const points = pointsOf(f.geometry);
    const kind = kindOf(f.properties);
    const scale = heightOf(f.properties) / TREE_METRES[kind];

    points.forEach(([lon = 0, lat = 0]) => {
      // Each turned its own way, the same each time
      instances[kind].push({ lonLat: [lon, lat], heading: turned(i), scale });
    });
  });

  const before = options.before ? { before: options.before } : {};
  const layer = addModels({ data: treeModel(options.colors), instances: instances.broadleaved, ...before });

  layer.companions.push(addModels({ data: coniferModel(options.colors), instances: instances.conifer, ...before }));

  return layer;
};
