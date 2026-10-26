/**
 * The street furniture of a tile, from OpenMapTiles' layers: its points of interest of the street where they stand
 * (bus stops' shelters, waste baskets, post boxes, drinking fountains, bicycle racks), each facing the nearest street;
 * benches along the pedestrian streets and the paths of the parks and gardens. The same each time the tile is cut
 */

import type { TileFeature } from '../../basemap/mvt.ts';
import { latitude } from '../../util/geo.ts';
import type { Priority } from '../basemap.worker.ts';
import { lineAnchors } from './labels.ts';
import { aborted, lonLat, type Renderer, tile } from './tiles.ts';
import { inRings, thinned, treeHash } from './trees.ts';

/** The kinds of furniture, in the order of their numbers (`TREE_NUMBERS`' kind) */
export const FURNITURE = ['shelter', 'bin', 'postbox', 'fountain', 'rack', 'bench'] as const;

export type FurnitureKind = (typeof FURNITURE)[number];

/** The kind of a point of interest by its OpenMapTiles subclass */
const OF_SUBCLASS: Readonly<Record<string, FurnitureKind>> = {
  bus_stop: 'shelter',
  waste_basket: 'bin',
  post_box: 'postbox',
  drinking_water: 'fountain',
  bicycle_parking: 'rack',
};

/** The streets a piece of furniture faces: OpenMapTiles' classes of roads and pedestrian streets */
const STREETS = new Set(['primary', 'secondary', 'tertiary', 'minor', 'service', 'trunk']);

/** Metres a piece of furniture looks for its street within */
const FACING_METRES = 25;

/** Benches: metres apart along a pedestrian street (every other one on its other side) and a park's path, metres
 * from their middle */
const BENCHES = { street: [24, 3.2], path: [18, 1.3] } as const;

/** The points of a tile's layer as x, y and its features */
const pointsOf = (features: readonly TileFeature[]) => features.filter((f) => f.type === 1);

/**
 * The street furniture of a tile: longitude, latitude, scale, heading (degrees, facing its street or path), rank (in
 * [0, 1): the page keeps the lowest far from the view) and kind (`FURNITURE`' index) of each, as the trees' numbers
 * (`TREE_NUMBERS`); past `maxObjects`, thinned evenly
 */
export const furniture = async (
  r: Renderer,
  z: number,
  x: number,
  y: number,
  id: number,
  maxObjects: number,
  priority?: Priority,
) => {
  const url = r.tiles.replace('{z}', String(z)).replace('{x}', String(x)).replace('{y}', String(y));
  const layers = await tile(url, priority);

  if (!layers || aborted.has(id)) return undefined;

  const poi = layers.get('poi');
  const roads = layers.get('transportation');
  const extent = roads?.extent ?? poi?.extent ?? 4096;
  // Tile units a metre at the tile's middle
  const units = extent / ((40075016.686 * Math.cos((latitude((y + 0.5) / 2 ** z) * Math.PI) / 180)) / 2 ** z);
  const streets = (roads?.features ?? []).filter((f) => f.type === 2 && STREETS.has(String(f.properties.class)));
  // The parks', gardens' and lawns' outlines, each with its bounds (most points tested are outside them)
  const green = (layers.get('landcover')?.features ?? [])
    .filter((f) => f.type === 3 && String(f.properties.class) === 'grass')
    .map((f) => {
      const outer = f.geometry[0] ?? [];
      const xs = outer.filter((_, i) => i % 2 === 0);
      const ys = outer.filter((_, i) => i % 2 === 1);

      return { rings: f.geometry, bounds: [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)] };
    });
  const inGreen = (px: number, py: number) =>
    green.some(
      ({ rings, bounds: [x0 = 0, y0 = 0, x1 = 0, y1 = 0] }) =>
        px >= x0 && px <= x1 && py >= y0 && py <= y1 && inRings(rings, px, py),
    );
  const found: number[] = [];
  const push = (px: number, py: number, heading: number, rank: number, kind: FurnitureKind) => {
    if (px < 0 || py < 0 || px >= extent || py >= extent) return;

    const [lon, lat] = lonLat(z, x, y, extent, px, py);

    found.push(lon, lat, 1, heading, rank, FURNITURE.indexOf(kind));
  };
  // The streets' segments in a grid of cells as wide as the distance looked within: each search reads nine cells
  const cell = FACING_METRES * units;
  const grid = new Map<number, number[]>();
  const cellOf = (cx: number, cy: number) => cx * 4096 + cy;

  streets.forEach((f) => {
    f.geometry.forEach((line) => {
      for (let i = 2; i + 1 < line.length; i += 2) {
        const [ax, ay, bx, by] = [line[i - 2] ?? 0, line[i - 1] ?? 0, line[i] ?? 0, line[i + 1] ?? 0];
        const [x0, x1] = [Math.floor(Math.min(ax, bx) / cell), Math.floor(Math.max(ax, bx) / cell)];
        const [y0, y1] = [Math.floor(Math.min(ay, by) / cell), Math.floor(Math.max(ay, by) / cell)];

        for (let cx = x0; cx <= x1; cx += 1) {
          for (let cy = y0; cy <= y1; cy += 1) {
            const list = grid.get(cellOf(cx, cy)) ?? [];

            list.push(ax, ay, bx, by);
            grid.set(cellOf(cx, cy), list);
          }
        }
      }
    });
  });

  /** The heading of something at (px, py) facing the nearest street within `FACING_METRES`, else its own */
  const facing = (px: number, py: number, own: number): number => {
    let [best, nx, ny] = [cell * cell, 0, 0];
    const [cx, cy] = [Math.floor(px / cell), Math.floor(py / cell)];

    for (let gx = cx - 1; gx <= cx + 1; gx += 1) {
      for (let gy = cy - 1; gy <= cy + 1; gy += 1) {
        const list = grid.get(cellOf(gx, gy)) ?? [];

        for (let i = 0; i + 3 < list.length; i += 4) {
          const [ax, ay, bx, by] = [list[i] ?? 0, list[i + 1] ?? 0, list[i + 2] ?? 0, list[i + 3] ?? 0];
          const [dx, dy] = [bx - ax, by - ay];
          const length = dx * dx + dy * dy;
          const t = length > 0 ? Math.max(0, Math.min(1, ((px - ax) * dx + (py - ay) * dy) / length)) : 0;
          const [ex, ey] = [ax + t * dx - px, ay + t * dy - py];
          const d = ex * ex + ey * ey;

          if (d < best) [best, nx, ny] = [d, ex, ey];
        }
      }
    }
    if (nx === 0 && ny === 0) return own;

    // Its front toward the street (y towards the south in the tile)
    return (Math.atan2(nx, -ny) * 180) / Math.PI;
  };

  pointsOf(poi?.features ?? []).forEach((f) => {
    const kind = OF_SUBCLASS[String(f.properties.subclass)];

    if (!kind) return;
    f.geometry.forEach(([px = 0, py = 0]) => {
      const rank = treeHash(Math.floor(px), Math.floor(py), FURNITURE.indexOf(kind), 31);

      push(px, py, facing(px, py, rank * 360), rank, kind);
    });
  });

  // Benches along the pedestrian streets, and the paths through the grass of the parks and gardens, facing them
  (roads?.features ?? []).forEach((f) => {
    const subclass = String(f.properties.subclass);
    const street = String(f.properties.class) === 'path' && subclass === 'pedestrian';
    const path = String(f.properties.class) === 'path' && (subclass === 'footway' || subclass === 'path');

    if (f.type !== 2 || !(street || path)) return;

    const [spacing, side] = street ? BENCHES.street : BENCHES.path;

    f.geometry.forEach((line) => {
      lineAnchors(line, spacing * units).forEach(([px = 0, py = 0, ax = 0, ay = 0, bx = 0, by = 0, , along = 0], k) => {
        if (path && !inGreen(px, py)) return;

        const length = Math.hypot(bx - ax, by - ay) || 1;
        const sign = k % 2 === 0 ? 1 : -1;
        const [nx, ny] = [(-(by - ay) / length) * sign, ((bx - ax) / length) * sign];
        const rank = treeHash(Math.floor(px), Math.floor(py), Math.floor(along), 37);

        // Beside the line, its front toward it
        push(px + nx * side * units, py + ny * side * units, (Math.atan2(-nx, ny) * 180) / Math.PI, rank, 'bench');
      });
    });
  });

  return thinned(found, maxObjects);
};
