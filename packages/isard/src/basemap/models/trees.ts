/**
 * The trees of a vector map (`VectorTiles.trees`) and of the trees layers (`addTrees`): low-poly trees made here as glTF
 * binaries (no file to download), a broadleaved one and a conifer, their trunk and crown flat-shaded in their colors,
 * as high as `TREE_METRES` says.
 */

import { TREE_METRES } from '../woods.ts';
import { glb, join, revolve } from './meshes.ts';

/** Sides of the trunk and of the crown near the view; of the crown far away (a pyramid), of the trunk there */
const SIDES = 7;
const FAR_SIDES = 4;
const FAR_TRUNK_SIDES = 3;

/** Colors of the trunk, of the broadleaved crown and of the conifers' (linear RGBA, as glTF's `baseColorFactor`) */
export interface TreeColors {
  trunk: [number, number, number, number];
  crown: [number, number, number, number];
  conifer: [number, number, number, number];
}

const DEFAULT_COLORS: TreeColors = {
  trunk: [0.2, 0.12, 0.07, 1],
  crown: [0.12, 0.27, 0.08, 1],
  conifer: [0.05, 0.16, 0.08, 1],
};

/**
 * A broadleaved tree as a glTF binary, about 10 metres high: a trunk and a rounded crown in `colors`; `far`: the
 * same simplified for far away, a few faces (some 30 triangles instead of 100)
 */
export const treeModel = (colors: Partial<TreeColors> = {}, far = false): Uint8Array<ArrayBuffer> => {
  const { trunk, crown } = { ...DEFAULT_COLORS, ...colors };

  if (far) {
    const stem = revolve(
      [
        [0, 0.3],
        [3, 0.22],
      ],
      FAR_TRUNK_SIDES,
    );
    const top = revolve(
      [
        [2.4, 0.8],
        [5.6, 2.9],
        [TREE_METRES.broadleaved, 0],
      ],
      FAR_SIDES,
    );

    return glb([stem, top], [trunk, crown]);
  }

  const parts = [
    revolve(
      [
        [0, 0.28],
        [3.2, 0.2],
      ],
      SIDES,
    ),
    revolve(
      [
        [2.4, 0.6],
        [3.6, 2.4],
        [5.6, 2.9],
        [7.8, 2.3],
        [9.4, 1.1],
        [TREE_METRES.broadleaved, 0],
      ],
      SIDES,
    ),
  ];

  return glb(parts, [trunk, crown]);
};

/** A cone of the conifers' crown: from `base` metres up, `radius` wide, to its point at `top` */
const cone = (base: number, radius: number, top: number) =>
  revolve(
    [
      [base, radius],
      [top, 0],
    ],
    SIDES,
  );

/**
 * A conifer as a glTF binary, about 11 metres high: a trunk and three cones one over the other in `colors`; `far`: one
 * pyramid on a trunk of three faces for far away (some 17 triangles instead of 63)
 */
export const coniferModel = (colors: Partial<TreeColors> = {}, far = false): Uint8Array<ArrayBuffer> => {
  const { trunk, conifer } = { ...DEFAULT_COLORS, ...colors };

  if (far) {
    const stem = revolve(
      [
        [0, 0.24],
        [2, 0.18],
      ],
      FAR_TRUNK_SIDES,
    );
    const top = revolve(
      [
        [1.4, 2.3],
        [TREE_METRES.conifer, 0],
      ],
      FAR_SIDES,
    );

    return glb([stem, top], [trunk, conifer]);
  }
  const tiers = [cone(1.4, 2.4, 5.4), cone(3.6, 1.9, 8), cone(6, 1.3, TREE_METRES.conifer)];
  const crown = join(...tiers);
  const stem = revolve(
    [
      [0, 0.24],
      [2, 0.18],
    ],
    SIDES,
  );

  return glb([stem, crown], [trunk, conifer]);
};
