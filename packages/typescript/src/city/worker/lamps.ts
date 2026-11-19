/** The street lamps of a tile: points along its streets, on one side then the other, the same each time the tile is cut */

import { besideLine, lineAnchors } from '../../decoding/basemap/lines.ts';
import type { WorkOf } from '../../decoding/basemap/protocol.ts';
import { aborted, lonLat, type Renderer, tile } from '../../decoding/basemap/tiles.ts';
import { context, filter } from '../../style/vectorstyle.ts';
import { tileMetres, tileUrl } from '../../util/geo.ts';
import { thinned, treeHash } from './trees.ts';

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
 * (degrees, facing the street) and rank (in [0, 1): the page keeps the lowest far from the view) of each, as things
 * placed (`PLACED_NUMBERS`, the kind 0); past `maxLamps`, thinned evenly. A street in several layers has its lamps once
 */
export const lamps = async (r: Renderer, work: WorkOf<'lamps'>) => {
  const { z, x, y, id, spacing, maxLamps, priority } = work;

  const url = tileUrl(r.tiles, z, x, y);
  const layers = await tile(url, priority);

  if (!layers || aborted.has(id)) return undefined;

  // Metres across the tile at its middle: the distances in tile units
  const across = tileMetres(z, y);
  const seen = new Set<object>();
  const found: number[] = [];

  r.layers.forEach((layer) => {
    const data = layers.get(layer['source-layer'] ?? '');

    if (!data) return;

    const units = data.extent / across;

    data.features.forEach((f) => {
      const side = SIDE_METRES[String(f.properties.class)];

      if (f.type !== 2 || side === undefined || seen.has(f) || !filter(layer.filter, context(f, z))) return;
      seen.add(f);
      f.geometry.forEach((line) => {
        lineAnchors(line, spacing * units).forEach((anchor, k) => {
          // On one side of the street, then on the other, facing it
          const [lx, ly, heading] = besideLine(anchor, k, side * units);

          if (lx < 0 || ly < 0 || lx >= data.extent || ly >= data.extent) return;

          const [lon, lat] = lonLat(z, x, y, data.extent, lx, ly);
          const rank = treeHash(Math.floor(lx), Math.floor(ly), Math.floor(anchor[6] ?? 0), 29);

          found.push(lon, lat, 1, heading, rank, 0);
        });
      });
    });
  });

  return thinned(found, maxLamps);
};
