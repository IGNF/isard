/** The street lamps of a tile: points along its streets, on one side then the other, the same each time the tile is cut */

import { TREE_NUMBERS } from '../../basemap/trees.ts';
import { context, filter } from '../../basemap/vectorstyle.ts';
import { latitude } from '../../util/geo.ts';
import type { Priority } from '../basemap.worker.ts';
import { lineAnchors } from './labels.ts';
import { aborted, lonLat, type Renderer, tile } from './tiles.ts';
import { treeHash } from './trees.ts';

/** Metres from a street's middle to its lamps, by OpenMapTiles' class of road (none along the others: motorways,
 * paths, railways) */
const SIDE_METRES: Readonly<Record<string, number>> = {
  primary: 8,
  secondary: 7,
  tertiary: 6,
  minor: 5,
  service: 4,
};

/**
 * Lamps along the lines of the renderer's layers in a tile, `spacing` metres apart along each street, every other
 * one on its other side, as far from its middle as its class says (`SIDE_METRES`): longitude, latitude, scale, heading
 * (degrees, facing the street) and rank (in [0, 1): the page keeps the lowest far from the view) of each, as the trees'
 * numbers (`TREE_NUMBERS`, the kind 0); past `maxLamps`, thinned evenly. A street in several layers has its lamps once
 */
export const lamps = async (
  r: Renderer,
  z: number,
  x: number,
  y: number,
  id: number,
  spacing: number,
  maxLamps: number,
  priority?: Priority,
) => {
  const url = r.tiles.replace('{z}', String(z)).replace('{x}', String(x)).replace('{y}', String(y));
  const layers = await tile(url, priority);

  if (!layers || aborted.has(id)) return undefined;

  // Metres across the tile at its middle: the distances in tile units
  const tileMetres = (40075016.686 * Math.cos((latitude((y + 0.5) / 2 ** z) * Math.PI) / 180)) / 2 ** z;
  const seen = new Set<object>();
  const found: number[] = [];

  r.layers.forEach((layer) => {
    const data = layers.get(layer['source-layer'] ?? '');

    if (!data) return;

    const units = data.extent / tileMetres;

    data.features.forEach((f) => {
      const side = SIDE_METRES[String(f.properties.class)];

      if (f.type !== 2 || side === undefined || seen.has(f) || !filter(layer.filter, context(f, z))) return;
      seen.add(f);
      f.geometry.forEach((line) => {
        lineAnchors(line, spacing * units).forEach(
          ([px = 0, py = 0, ax = 0, ay = 0, bx = 0, by = 0, , along = 0], k) => {
            const length = Math.hypot(bx - ax, by - ay) || 1;
            // Its side of the street: to the left of the line, then to the right
            const sign = k % 2 === 0 ? 1 : -1;
            const [nx, ny] = [(-(by - ay) / length) * sign, ((bx - ax) / length) * sign];
            const [lx, ly] = [px + nx * side * units, py + ny * side * units];

            if (lx < 0 || ly < 0 || lx >= data.extent || ly >= data.extent) return;

            const [lon, lat] = lonLat(z, x, y, data.extent, lx, ly);
            // Facing the street: the model's front toward the line (y towards the south in the tile)
            const heading = (Math.atan2(-nx, ny) * 180) / Math.PI;
            const rank = treeHash(Math.floor(lx), Math.floor(ly), Math.floor(along), 29);

            found.push(lon, lat, 1, heading, rank, 0);
          },
        );
      });
    });
  });

  // Too many: one in so many kept, the same ones each time
  const count = found.length / TREE_NUMBERS;
  const keep = count > maxLamps ? maxLamps / count : 1;
  const out: number[] = [];

  for (let i = 0; i < count; i += 1) {
    if (keep >= 1 || (found[i * TREE_NUMBERS + 4] ?? 0) < keep)
      out.push(...found.slice(i * TREE_NUMBERS, (i + 1) * TREE_NUMBERS));
  }

  return Float64Array.from(out);
};
