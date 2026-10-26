/** The trees of a tile: points scattered over the woods of its polygons, the same each time the tile is cut */

import { coniferShare, TREE_NUMBERS } from '../../basemap/trees.ts';
import { context, filter } from '../../basemap/vectorstyle.ts';
import { latitude } from '../../util/geo.ts';
import type { Priority } from '../basemap.worker.ts';
import { aborted, lonLat, type Renderer, tile } from './tiles.ts';

/** Things as the trees' numbers (`TREE_NUMBERS`), past `max` thinned evenly by their rank: one in so many kept, the
 * same ones each time */
export const thinned = (found: readonly number[], max: number): Float64Array => {
  const count = found.length / TREE_NUMBERS;
  const keep = count > max ? max / count : 1;
  const out: number[] = [];

  for (let i = 0; i < count; i += 1) {
    if (keep >= 1 || (found[i * TREE_NUMBERS + 4] ?? 0) < keep)
      out.push(...found.slice(i * TREE_NUMBERS, (i + 1) * TREE_NUMBERS));
  }

  return Float64Array.from(out);
};

/** A number in [0, 1) from four integers, the same for the same ones: where a tree stands in its cell, its size */
export const treeHash = (a: number, b: number, c: number, d: number): number => {
  let h = Math.imul(a ^ 0x9e3779b9, 0x85ebca6b) ^ Math.imul(b ^ 0xc2b2ae35, 0x27d4eb2f);

  h = Math.imul(h ^ (h >>> 15) ^ Math.imul(c, 0x165667b1), 0x2c1b3c6d);
  h = Math.imul(h ^ (h >>> 13) ^ Math.imul(d, 0x297a2d39), 0x297a2d39);

  return ((h ^ (h >>> 16)) >>> 0) / 2 ** 32;
};

/** Whether a point lies in rings (interleaved points, unclosed or closed), even-odd: the holes cut out */
export const inRings = (rings: readonly (readonly number[])[], px: number, py: number): boolean =>
  rings.reduce((inside, ring) => {
    const n = ring.length / 2;
    let crossings = 0;

    for (let i = 0, j = n - 1; i < n; j = i, i += 1) {
      const [xi, yi, xj, yj] = [ring[i * 2] ?? 0, ring[i * 2 + 1] ?? 0, ring[j * 2] ?? 0, ring[j * 2 + 1] ?? 0];

      if (yi > py !== yj > py && px < ((xj - xi) * (py - yi)) / (yj - yi) + xi) crossings += 1;
    }

    return crossings % 2 === 1 ? !inside : inside;
  }, false);

/**
 * Points scattered over a polygon (its rings, tile units) on a jittered grid of `cell` tile units, the grid and the
 * jitter fixed by the tile (`seed`): the same trees whenever the tile is cut again, none twice across tiles (the points
 * past the tile's edge left to its neighbour). Past `maxCells` cells over the polygon (a tile of a coarse level), the
 * cells grow until they are no more. Each point with a number in [0, 1) for its size and heading
 */
export const scatter = (
  rings: readonly (readonly number[])[],
  extent: number,
  spacing: number,
  seed: [number, number, number],
  maxCells = Number.POSITIVE_INFINITY,
): [x: number, y: number, k: number][] => {
  const outer = rings[0] ?? [];
  // The bounds of the outer ring (a loop: a spread of a ring of many points would overflow the call stack)
  const bounds = [
    Number.POSITIVE_INFINITY,
    Number.POSITIVE_INFINITY,
    Number.NEGATIVE_INFINITY,
    Number.NEGATIVE_INFINITY,
  ];

  for (let i = 0; i + 1 < outer.length; i += 2) {
    const [x, y] = [outer[i] ?? 0, outer[i + 1] ?? 0];

    bounds[0] = Math.min(bounds[0] ?? x, x);
    bounds[1] = Math.min(bounds[1] ?? y, y);
    bounds[2] = Math.max(bounds[2] ?? x, x);
    bounds[3] = Math.max(bounds[3] ?? y, y);
  }

  const [x0, y0] = [Math.max(0, bounds[0] ?? 0), Math.max(0, bounds[1] ?? 0)];
  const [x1, y1] = [Math.min(extent, bounds[2] ?? 0), Math.min(extent, bounds[3] ?? 0)];

  if (!(spacing > 0) || x0 >= x1 || y0 >= y1) return [];

  const cells = ((x1 - x0) / spacing) * ((y1 - y0) / spacing);
  const cell = cells > maxCells ? spacing * Math.sqrt(cells / maxCells) : spacing;
  const [cx0, cx1, cy0, cy1] = [
    Math.floor(x0 / cell),
    Math.ceil(x1 / cell),
    Math.floor(y0 / cell),
    Math.ceil(y1 / cell),
  ];
  const [z, x, y] = seed;
  const tileSeed = Math.imul(z + 1, 0x01000193) ^ Math.imul(x, 0x5bd1e995) ^ Math.imul(y, 0x1b873593);

  return Array.from({ length: Math.max(0, cy1 - cy0) }, (_, j) => cy0 + j).flatMap((cy) =>
    Array.from({ length: Math.max(0, cx1 - cx0) }, (_, i) => cx0 + i).flatMap((cx): [number, number, number][] => {
      const px = (cx + treeHash(tileSeed, cx, cy, 1)) * cell;
      const py = (cy + treeHash(tileSeed, cx, cy, 2)) * cell;

      if (px < 0 || py < 0 || px >= extent || py >= extent || !inRings(rings, px, py)) return [];

      return [[px, py, treeHash(tileSeed, cx, cy, 3)]];
    }),
  );
};

/**
 * Trees over the polygons of the renderer's layers in a tile: longitude, latitude, scale (0.75 to 1.25), heading
 * (degrees), rank (in [0, 1): the page keeps the lowest far from the view) and kind (1 a conifer, as many as its wood's
 * `coniferShare`, else 0) of each, `spacing[s]` metres apart in layer `s` on a jittered grid; past `maxTrees`, thinned
 * evenly
 */
export const trees = async (
  r: Renderer,
  z: number,
  x: number,
  y: number,
  id: number,
  spacing: number[],
  maxTrees: number,
  priority?: Priority,
) => {
  const url = r.tiles.replace('{z}', String(z)).replace('{x}', String(x)).replace('{y}', String(y));
  const layers = await tile(url, priority);

  if (!layers || aborted.has(id)) return undefined;

  // Metres across the tile at its middle: the cells in tile units
  const tileMetres = (40075016.686 * Math.cos((latitude((y + 0.5) / 2 ** z) * Math.PI) / 180)) / 2 ** z;
  const found: [x: number, y: number, k: number, extent: number, conifers: number][] = [];

  r.layers.forEach((layer, s) => {
    const metres = spacing[s] ?? 0;
    const data = layers.get(layer['source-layer'] ?? '');

    if (!data || !(metres > 0)) return;

    const cell = (metres / tileMetres) * data.extent;

    data.features.forEach((f) => {
      if (f.type !== 3 || !filter(layer.filter, context(f, z))) return;

      const conifers = coniferShare(f.properties);

      // Its polygons: an outline (clockwise on screen) and the holes after it
      const polygons = f.geometry.reduce<number[][][]>((list, ring) => {
        let area = 0;

        for (let i = 0; i + 1 < ring.length; i += 2) {
          const j = (i + 2) % ring.length;

          area += (ring[i] ?? 0) * (ring[j + 1] ?? 0) - (ring[j] ?? 0) * (ring[i + 1] ?? 0);
        }
        if (area > 0) list.push([ring]);
        else if (area < 0) list.at(-1)?.push(ring);

        return list;
      }, []);

      polygons.forEach((rings) => {
        scatter(rings, data.extent, cell, [z, x, y], maxTrees * 4).forEach(([px, py, k]) => {
          found.push([px, py, k, data.extent, conifers]);
        });
      });
    });
  });

  // Too many: one in so many kept, the same ones each time
  const keep = found.length > maxTrees ? maxTrees / found.length : 1;
  const kept = found.filter(([, , k]) => keep >= 1 || treeHash(Math.floor(k * 2 ** 31), z, x, y) < keep);
  const out = new Float64Array(kept.length * TREE_NUMBERS);

  kept.forEach(([px, py, k, extent, conifers], i) => {
    const [lon, lat] = lonLat(z, x, y, extent, px, py);
    const rank = treeHash(Math.floor(k * 2 ** 31), 7, 11, 13);
    const conifer = treeHash(Math.floor(k * 2 ** 31), 3, 5, 17) < conifers ? 1 : 0;

    out.set([lon, lat, 0.75 + 0.5 * k, (k * 7919) % 360, rank, conifer], i * TREE_NUMBERS);
  });

  return out;
};
