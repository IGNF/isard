/**
 * Trees at the points of a source that has them (a city's open data of its street trees, OpenStreetMap's
 * `natural=tree`), as the basemap's trees are drawn: a broadleaved model and a conifer, each on a layer in one instanced
 * draw, scaled to the tree's height when the data gives it.
 */

import { type FeatureData, featuresOf, type Geometry, type Position, type Properties } from '../data/features.ts';
import { loadedEngine } from '../engine-loader.ts';
import type { Placement } from '../types.ts';
import { isRecord } from '../util/guards.ts';
import type { ModelLayer, ModelOptions } from './models.api.ts';

/** Colors of the trees' trunk, of the broadleaved crown and of the conifers' (RGBA from 0 to 1 as the screen shows them,
 * sRGB); each one not given the model's own */
export interface TreeColors {
  trunk: [number, number, number, number];
  crown: [number, number, number, number];
  conifer: [number, number, number, number];
}

/** A tree's built-in model and its colors (`ModelOptions.builtIn`, `colors`): of `colors`, its trunk's and its crown's */
export const treeModel = (
  conifer: boolean,
  far: boolean,
  colors: Partial<TreeColors> = {},
): Pick<ModelOptions, 'builtIn' | 'colors'> => {
  const crown = conifer ? colors.conifer : colors.crown;
  const own = { ...(colors.trunk && { trunk: colors.trunk }), ...(crown && { crown }) };
  const name = conifer ? 'conifer' : 'broadleaved';

  return { builtIn: far ? `${name}-far` : name, ...(Object.keys(own).length > 0 && { colors: own }) };
};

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
  /** Per kind, the trees' points (longitude, latitude), features and heights */
  const kinds: Record<TreeKind, { points: number[]; features: number[]; heights: number[] }> = {
    broadleaved: { points: [], features: [], heights: [] },
    conifer: { points: [], features: [], heights: [] },
  };

  featuresOf(options.data).forEach((f, i) => {
    const trees = kinds[kindOf(f.properties)];
    const height = heightOf(f.properties);

    pointsOf(f.geometry).forEach(([lon = 0, lat = 0]) => {
      trees.points.push(lon, lat);
      trees.features.push(i);
      trees.heights.push(height);
    });
  });

  // Each scaled to its height and turned its own way, the same each time (`isard_layers::city::placed::trees::standing`)
  const instances = (kind: TreeKind) => {
    const { points, features, heights } = kinds[kind];

    return loadedEngine().treeInstances(
      Float64Array.from(points),
      Uint32Array.from(features),
      Float64Array.from(heights),
      kind === 'conifer',
    );
  };
  const before = options.before ? { before: options.before } : {};
  const layer = addModels({ ...treeModel(false, false, options.colors), instances: [], ...before });
  const conifers = addModels({ ...treeModel(true, false, options.colors), instances: [], ...before });

  layer.setInstances(instances('broadleaved'));
  conifers.setInstances(instances('conifer'));
  layer.companions.push(conifers);

  return layer;
};
