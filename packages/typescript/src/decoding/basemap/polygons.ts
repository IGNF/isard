/** The polygons of a vector tile's features, the buildings the wind of the streets goes round (`VectorTiles.streetWind`,
 * `weather/worker/street.ts`): their style's filters still read in TypeScript (`style/vectorstyle.ts`) until the
 * weather's slice */

import type { TileFeature, Value } from '../../data/mvt.ts';
import { context, filter } from '../../style/vectorstyle.ts';
import { tileUrl } from '../../util/geo.ts';
import type { TileAt } from './protocol.ts';
import { aborted, type Renderer, tile } from './tiles.ts';

/** The polygons of a tile in Mercator [0, 1] (each a first ring, its outline, then its holes) and their properties */
export interface TilePolygons {
  arrays: {
    points: Float64Array;
    ringStart: Uint32Array;
    polygonStart: Uint32Array;
    feature: Uint32Array;
  };
  properties: Record<string, Value>[];
}

/**
 * The polygons of a tile's features in the renderer's fill layers (each feature once, whichever layers keep it), in
 * Mercator [0, 1]: a ring turning clockwise in tile units (y down) starts a polygon, the others are its holes (the
 * vector tile specification)
 */
export const polygons = async (r: Renderer, work: TileAt) => {
  const { z, x, y, id, priority } = work;

  const url = tileUrl(r.tiles, z, x, y);
  const layers = await tile(url, priority, id);
  const out = {
    points: [] as number[],
    ringStart: [] as number[],
    polygonStart: [] as number[],
    feature: [] as number[],
  };
  const properties: Record<string, Value>[] = [];

  if (!layers || aborted.has(id)) return undefined;

  const seen = new Set<TileFeature>();
  const n = 2 ** z;

  r.layers.forEach((layer) => {
    const data = layers.get(layer['source-layer'] ?? '');

    if (!data) return;
    data.features.forEach((f) => {
      if (f.type !== 3 || seen.has(f) || !filter(layer.filter, context(f, z))) return;
      seen.add(f);

      const index = properties.length;

      properties.push(f.properties);
      f.geometry.forEach((ring) => {
        // Twice the signed area: positive for a ring turning clockwise on screen, an outline
        let area = 0;

        for (let i = 0; i + 1 < ring.length; i += 2) {
          const j = (i + 2) % ring.length;

          area += (ring[i] ?? 0) * (ring[j + 1] ?? 0) - (ring[j] ?? 0) * (ring[i + 1] ?? 0);
        }
        if (area === 0) return;
        if (area > 0 || out.polygonStart.length === 0 || out.feature.at(-1) !== index) {
          out.polygonStart.push(out.ringStart.length);
          out.feature.push(index);
        }
        out.ringStart.push(out.points.length / 2);
        for (let i = 0; i + 1 < ring.length; i += 2) {
          out.points.push((x + (ring[i] ?? 0) / data.extent) / n, (y + (ring[i + 1] ?? 0) / data.extent) / n);
        }
      });
    });
  });
  out.ringStart.push(out.points.length / 2);
  out.polygonStart.push(out.ringStart.length - 1);

  return {
    arrays: {
      points: Float64Array.from(out.points),
      ringStart: Uint32Array.from(out.ringStart),
      polygonStart: Uint32Array.from(out.polygonStart),
      feature: Uint32Array.from(out.feature),
    },
    properties,
  } satisfies TilePolygons;
};
