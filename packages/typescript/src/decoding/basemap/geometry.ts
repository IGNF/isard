/** A vector tile cut into geometry for the engine: the polygons of the extrusions, the fills, lines and buildings of
 * `vectors()` with their style per feature (evaluated by the vector tiles module, `isard-layers::vector_tiles::styles`),
 * made ready for the GPU by the vector tiles module */

import { clipLine, clipRing } from '../../cartography/clip.ts';
import { type RoofMode, roofHeightOf, roofNumber, roofShapeOf } from '../../city/roofs.ts';
import type { TileFeature, Value } from '../../data/mvt.ts';
import { context, filter, vectorKind } from '../../style/vectorstyle.ts';
import { metresAt, tileUrl } from '../../util/geo.ts';
import { styleVectorTile, tessellateVectorTile, VectorStyle } from '../../wasm/isard_vector_tiles.js';
import { loadVectorTilesModule, recoverFromTrap, vectorTilesModule } from './module.ts';
import type { TileAt, TileMesh, TilePolygons, TileStyles, TileVectors, WorkOf } from './protocol.ts';
import { aborted, type Renderer, renderers, tile, tileBytes } from './tiles.ts';

/**
 * The polygons of a tile's features in the renderer's fill layers (each feature once, whichever layers keep it), in
 * Mercator [0, 1]: a ring turning clockwise in tile units (y down) starts a polygon, the others are its holes (the
 * vector tile specification)
 */
export const polygons = async (r: Renderer, work: TileAt) => {
  const { z, x, y, id, priority } = work;

  const url = tileUrl(r.tiles, z, x, y);
  const layers = await tile(url, priority);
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

/** A building's roof for the engine: its shape's number (`roofShapeOf`; 0 none) and height (`roofHeightOf`) */
export const roofOf = (properties: Record<string, Value>, mode: RoofMode): [number, number] => {
  const shape = roofShapeOf(properties, mode);

  return [shape === undefined ? 0 : (roofNumber(shape) ?? 0), roofHeightOf(properties)];
};

/** Tile units of a quarter pixel (a tile is drawn 512 pixels across at its zoom): what lines are simplified to */
const SIMPLIFY_EXTENT_SHARE = 1 / 2048;

/**
 * A line with the points dropped that lie within `tolerance` of the line through their neighbours kept (Douglas–
 * Peucker): a sequence of photos every few metres (Panoramax's) drawn as many pieces under a pixel, each as wide as the
 * line, covered a pixel ten times over
 */
export const simplifyLine = (line: ArrayLike<number>, tolerance: number): number[] => {
  const count = line.length / 2;

  if (count <= 2) return Array.from(line);

  const keep = new Uint8Array(count);
  const stack: [number, number][] = [[0, count - 1]];
  const square = tolerance * tolerance;

  keep[0] = 1;
  keep[count - 1] = 1;
  while (stack.length > 0) {
    const [a, b] = stack.pop() ?? [0, 0];
    const [ax, ay, bx, by] = [line[a * 2] ?? 0, line[a * 2 + 1] ?? 0, line[b * 2] ?? 0, line[b * 2 + 1] ?? 0];
    const [dx, dy] = [bx - ax, by - ay];
    const length = dx * dx + dy * dy;
    let [far, farthest] = [-1, square];

    for (let i = a + 1; i < b; i += 1) {
      const [px, py] = [(line[i * 2] ?? 0) - ax, (line[i * 2 + 1] ?? 0) - ay];
      // Squared distance to the segment a–b (to a when it is a point)
      const t = length > 0 ? Math.max(0, Math.min(1, (px * dx + py * dy) / length)) : 0;
      const d = (px - t * dx) ** 2 + (py - t * dy) ** 2;

      if (d > farthest) [far, farthest] = [i, d];
    }
    if (far >= 0) {
      keep[far] = 1;
      stack.push([a, far], [far, b]);
    }
  }

  return Array.from(line).filter((_, i) => keep[i >> 1] === 1);
};

/**
 * The geometry of a feature of a tile of the source's level in the units of its tile `d` levels deeper at (`ox`, `oy`)
 * among the `2^d × 2^d` it holds (overzoom); undefined if none of it lies in that tile (its points' bounds outside
 * it or along its edge: nothing left once cut to it)
 */
const overzoomed = (
  geometry: readonly ArrayLike<number>[],
  extent: number,
  d: number,
  ox: number,
  oy: number,
): number[][] | undefined => {
  const scale = 2 ** d;
  const [x0, y0] = [ox * extent, oy * extent];
  const bounds = [
    Number.POSITIVE_INFINITY,
    Number.POSITIVE_INFINITY,
    Number.NEGATIVE_INFINITY,
    Number.NEGATIVE_INFINITY,
  ];

  geometry.forEach((part) => {
    for (let i = 0; i + 1 < part.length; i += 2) {
      const [px, py] = [(part[i] ?? 0) * scale - x0, (part[i + 1] ?? 0) * scale - y0];

      bounds[0] = Math.min(bounds[0] ?? px, px);
      bounds[1] = Math.min(bounds[1] ?? py, py);
      bounds[2] = Math.max(bounds[2] ?? px, px);
      bounds[3] = Math.max(bounds[3] ?? py, py);
    }
  });

  const [minX = 0, minY = 0, maxX = 0, maxY = 0] = bounds;

  if (maxX <= 0 || maxY <= 0 || minX >= extent || minY >= extent) return undefined;

  return geometry.map((part) => Array.from(part, (v, i) => v * scale - (i % 2 === 0 ? x0 : y0)));
};

/** The fills, lines and circles of the tile (`x`, `y` of `n` across) cut for the engine, sublayer after sublayer */
const geometrySink = (x: number, y: number, n: number) => {
  const fills: Record<
    'points' | 'ringStart' | 'polygonStart' | 'feature' | 'roofs' | 'roofHeights' | 'roofOutlines' | 'roofOutlineStart',
    number[]
  > = {
    points: [],
    ringStart: [],
    polygonStart: [],
    feature: [],
    // Per polygon, its block's roof (`roofOf`; flat for a fill), and the whole outline of a building the tile cuts
    // (its roof built over it: its ridges go on in the next tile)
    roofs: [],
    roofHeights: [],
    roofOutlines: [],
    roofOutlineStart: [],
  };
  const lines: Record<'points' | 'start' | 'feature', number[]> = { points: [], start: [], feature: [] };
  /** The points of the circle sublayers (Mercator), each with its styled feature */
  const circles: Record<'points' | 'feature', number[]> = { points: [], feature: [] };
  /** The first polygon, line and circle of each sublayer */
  const starts: Record<'fill' | 'line' | 'circle', number[]> = { fill: [], line: [], circle: [] };

  /** A point of the tile in Mercator */
  const mercator = (px: number, py: number, extent: number): [number, number] => [
    (x + px / extent) / n,
    (y + py / extent) / n,
  ];

  /** A polygon of styled feature `f` starts, with its roof */
  const polygon = (f: number, roof: number, roofHeight: number) => {
    fills.polygonStart.push(fills.ringStart.length);
    fills.feature.push(f);
    fills.roofs.push(roof);
    fills.roofHeights.push(roofHeight);
    fills.roofOutlineStart.push(fills.roofOutlines.length / 2);
  };

  /** Where each sublayer's polygons, lines and circles end so far (the next one's start) */
  const mark = () => {
    starts.fill.push(fills.polygonStart.length);
    starts.line.push(lines.start.length);
    starts.circle.push(circles.feature.length);
  };

  return {
    /** The next sublayer starts */
    sublayer: mark,
    /** A background: the whole tile filled */
    background: (f: number) => {
      polygon(f, 0, Number.NaN);
      fills.ringStart.push(fills.points.length / 2);
      fills.points.push(x / n, y / n, (x + 1) / n, y / n, (x + 1) / n, (y + 1) / n, x / n, (y + 1) / n);
    },
    /** Each point inside the tile (one on its edge is the next tile's too: drawn once) */
    circles: (geometry: readonly ArrayLike<number>[], f: number, extent: number) => {
      geometry.forEach((part) => {
        for (let i = 0; i + 1 < part.length; i += 2) {
          const [px = 0, py = 0] = [part[i], part[i + 1]];

          if (px < 0 || py < 0 || px >= extent || py >= extent) continue;
          circles.points.push(...mercator(px, py, extent));
          circles.feature.push(f);
        }
      });
    },
    /** The parts of a feature as lines of `f` cut to the tile (`closed`: a polygon's rings, each closed: its outline) */
    lines: (geometry: readonly ArrayLike<number>[], closed: boolean, f: number, extent: number) => {
      geometry.forEach((part) => {
        const line = closed && part.length >= 2 ? [...Array.from(part), part[0] ?? 0, part[1] ?? 0] : part;

        clipLine(line, extent).forEach((clipped) => {
          const run = simplifyLine(clipped, extent * SIMPLIFY_EXTENT_SHARE);

          lines.start.push(lines.points.length / 2);
          lines.feature.push(f);
          for (let i = 0; i + 1 < run.length; i += 2)
            lines.points.push(...mercator(run[i] ?? 0, run[i + 1] ?? 0, extent));
        });
      });
    },
    /** A feature's polygons cut to the tile, with their roof (a building's: the whole outline of one the tile cuts) */
    polygons: (
      geometry: readonly ArrayLike<number>[],
      f: number,
      [roof, roofHeight]: [number, number],
      extent: number,
    ) => {
      let outline = false;

      geometry.forEach((ring) => {
        // Twice the signed area: positive for a ring turning clockwise on screen, an outline (as `polygons`)
        let area = 0;

        for (let i = 0; i + 1 < ring.length; i += 2) {
          const j = (i + 2) % ring.length;

          area += (ring[i] ?? 0) * (ring[j + 1] ?? 0) - (ring[j] ?? 0) * (ring[i + 1] ?? 0);
        }
        if (area === 0) return;
        // A hole of an outline cut away: dropped
        if (area < 0 && !outline) return;

        const clipped = clipRing(ring, extent);

        if (area > 0) outline = clipped.length >= 6;
        if (clipped.length < 6) return;
        if (area > 0) {
          polygon(f, roof, roofHeight);
          // A building with a sloped roof the tile cuts: its whole outline (a flat one's as the tile cuts it)
          if (roof > 1 && Array.from(ring).some((v) => v < 0 || v > extent)) {
            for (let i = 0; i + 1 < ring.length; i += 2)
              fills.roofOutlines.push(...mercator(ring[i] ?? 0, ring[i + 1] ?? 0, extent));
          }
        }
        fills.ringStart.push(fills.points.length / 2);
        for (let i = 0; i + 1 < clipped.length; i += 2)
          fills.points.push(...mercator(clipped[i] ?? 0, clipped[i + 1] ?? 0, extent));
      });
    },
    /** The geometry once every sublayer is in, as `TileVectors` takes it (the ends of the last ones closed) */
    done: (): Pick<TileVectors, 'fills' | 'lines' | 'circles' | 'tile'> => {
      mark();
      fills.ringStart.push(fills.points.length / 2);
      fills.polygonStart.push(fills.ringStart.length - 1);
      fills.roofOutlineStart.push(fills.roofOutlines.length / 2);
      lines.start.push(lines.points.length / 2);

      return {
        fills: {
          points: Float64Array.from(fills.points),
          ringStart: Uint32Array.from(fills.ringStart),
          polygonStart: Uint32Array.from(fills.polygonStart),
          feature: Uint32Array.from(fills.feature),
          fillStart: Uint32Array.from(starts.fill),
          roofs: Uint8Array.from(fills.roofs),
          roofHeights: Float32Array.from(fills.roofHeights),
          roofOutlines: Float64Array.from(fills.roofOutlines),
          roofOutlineStart: Uint32Array.from(fills.roofOutlineStart),
          // Metres per Mercator unit at the tile's middle (its latitude's)
          roofMetres: metresAt((y + 0.5) / n),
        },
        lines: {
          points: Float64Array.from(lines.points),
          start: Uint32Array.from(lines.start),
          feature: Uint32Array.from(lines.feature),
          lineStart: Uint32Array.from(starts.line),
        },
        circles: {
          points: Float64Array.from(circles.points),
          feature: Uint32Array.from(circles.feature),
          circleStart: Uint32Array.from(starts.circle),
        },
        tile: Float64Array.of(x / n, y / n, (x + 1) / n, (y + 1) / n),
      };
    },
  };
};

/** Operators of the styles' expressions the module does not know, already reported */
const unsupported = new Set<string>();

/** A renderer's layers compiled by the vector tiles module: once, and again after a trap of the module (the objects of
 * its former instance gone with it); an operator it does not know reported once */
const compiledStyle = (r: Renderer): VectorStyle => {
  if (r.style?.instance === vectorTilesModule.instance) return r.style.value;

  const value = new VectorStyle(JSON.stringify(r.layers));

  value
    .unsupported()
    .filter((op) => !unsupported.has(op))
    .forEach((op) => {
      unsupported.add(op);
      console.warn(`isard: the style expression "${op}" is not supported`);
    });
  r.style = { value, instance: vectorTilesModule.instance };

  return value;
};

/** A call of the vector tiles module; a trap of it (its instance made again) an error of the tile */
const moduleCall = <T>(tileAt: string, call: () => T): T => {
  try {
    return call();
  } catch (error) {
    if (recoverFromTrap(error)) {
      throw new Error(`isard: the vector tiles module trapped styling the vector tile ${tileAt}`, { cause: error });
    }

    throw error;
  }
};

/** A styled feature's source layer, written as `StyledVectorTile.features` writes a background's */
const BACKGROUND = 0xffff_ffff;

/**
 * A tile's features in the renderer's layers as `vectors()` draws them, styled by the vector tiles module (from the
 * bytes of the tile of the source's deepest level past it: overzoom), and cut to the tile into `geometry` when given,
 * in the same order; undefined if the request was aborted
 */
const styled = async (
  r: Renderer,
  work: WorkOf<'vectors'>,
  geometry?: ReturnType<typeof geometrySink>,
): Promise<(TileStyles & Pick<TileVectors, 'properties' | 'sublayer'>) | undefined> => {
  const { z, x, y, id, priority, deepest = r.maxzoom, roofs: roofMode = 'data', covered = [] } = work;
  // Past the source's deepest level: cut from its tile there
  const d = Math.max(0, z - r.maxzoom);
  const [vz, vx, vy] = [z - d, Math.floor(x / 2 ** d), Math.floor(y / 2 ** d)];
  const [ox, oy] = [x - vx * 2 ** d, y - vy * 2 ** d];
  const layers = await tile(tileUrl(r.tiles, vz, vx, vy), priority);

  if (aborted.has(id)) return undefined;
  if (!(await loadVectorTilesModule()))
    throw new Error(`isard: no vector tiles module to style the tile ${z}/${x}/${y}`);

  const at = `${z}/${x}/${y}`;
  // No tile there: its backgrounds alone
  const bytes = (layers && tileBytes.get(layers)) ?? new Uint8Array();
  // The renderer restyled or dropped while the tile was fetched (its style freed): one compiled for this tile alone
  const live = renderers.get(work.key) === r;
  // Styled and read in a few calls, then freed (not after a trap: the objects went with the module's instance). Only a
  // trap can fail here: the tile's bytes were read whole when they came
  const out = moduleCall(at, () => {
    const style = live ? compiledStyle(r) : new VectorStyle(JSON.stringify(r.layers));
    const t = styleVectorTile(style, bytes, z, x, y, r.maxzoom, deepest, Float64Array.from(covered));
    const read = {
      styles: t.styles(),
      patterns: t.patterns(),
      features: geometry ? t.features() : new Uint32Array(),
      names: geometry ? t.layerNames() : [],
    };

    t.free();
    if (!live) style.free();

    return read;
  });
  const properties: Record<string, Value>[] = [];
  const sublayer: number[] = [];
  let next = 0;

  for (let f = 0; geometry && f * 4 < out.features.length; f += 1) {
    const [s = 0, l = 0, index = 0, outline = 0] = out.features.subarray(f * 4, f * 4 + 4);

    // The sublayers up to this feature's start
    for (; next <= s; next += 1) geometry.sublayer();
    sublayer.push(s);
    if (l === BACKGROUND) {
      properties.push({});
      geometry.background(f);
      continue;
    }

    const data = layers?.get(out.names[l] ?? '');
    const feature = data?.features[index];

    properties.push(feature?.properties ?? {});
    if (!data || !feature) continue;

    // In the units of the tile asked for (the same as the source's but past its deepest level)
    const parts = d > 0 ? overzoomed(feature.geometry, data.extent, d, ox, oy) : feature.geometry;
    const kind = vectorKind(r.layers[s] ?? { id: '', type: '' });

    if (!parts) continue;
    if (kind === 'circle') geometry.circles(parts, f, data.extent);
    // A polygon's rings, closed: its outline (a fill's in a line of its sublayer)
    else if (kind === 'line' || outline === 1)
      geometry.lines(parts, outline === 1 || feature.type === 3, f, data.extent);
    else {
      const roof: [number, number] = kind === 'extrusion' ? roofOf(feature.properties, roofMode) : [0, Number.NaN];

      geometry.polygons(parts, f, roof, data.extent);
    }
  }
  for (; geometry && next < r.layers.length; next += 1) geometry.sublayer();

  return { styles: out.styles, patterns: out.patterns, properties, sublayer: Uint16Array.from(sublayer) };
};

/** The styles alone of a tile's features in the renderer's layers, as `tileVectors` gives them (its paint changed:
 * the same features, in the same order) */
export const tileStyles = async (r: Renderer, work: WorkOf<'vectors'>): Promise<TileStyles | undefined> => {
  const out = await styled(r, work);

  return out && { styles: out.styles, patterns: out.patterns };
};

/**
 * The fills, lines, circles and buildings of a tile's features in the renderer's layers, cut to the tile, in Mercator
 * [0, 1], each with its style (`isard_data::style`: its primitive's values at four zooms over the range the tile is
 * drawn at)
 */
export const tileVectors = async (r: Renderer, work: WorkOf<'vectors'>): Promise<TileVectors | undefined> => {
  const geometry = geometrySink(work.x, work.y, 2 ** work.z);
  const out = await styled(r, work, geometry);

  return out && { ...geometry.done(), ...out };
};

/** A cut tile made ready for the GPU by the vector tiles module (`raised`: per sublayer, whether its polygons are
 * extruded into blocks); undefined after a trap of the module (the engine then does it on the main thread) */
export const tessellate = (out: TileVectors, raised: Uint8Array, prism: boolean): TileMesh | undefined => {
  const { fills, lines } = out;

  try {
    const t = tessellateVectorTile(
      fills.points,
      fills.ringStart,
      fills.polygonStart,
      fills.feature,
      fills.fillStart,
      lines.points,
      lines.start,
      lines.feature,
      lines.lineStart,
      raised,
      fills.roofs ?? new Uint8Array(),
      fills.roofHeights ?? new Float32Array(),
      fills.roofOutlines ?? new Float64Array(),
      fills.roofOutlineStart ?? new Uint32Array(),
      fills.roofMetres ?? 0,
      prism,
      out.tile ?? new Float64Array(),
    );
    const mesh: TileMesh = {
      vertices: t.vertices(),
      indices: t.indices(),
      fillRanges: t.fillRanges(),
      prism: t.prism(),
      pieces: t.pieces(),
      lineTable: t.lineTable(),
      lineRanges: t.lineRanges(),
      blocks: t.blocks(),
      blockIndices: t.blockIndices(),
      blockRanges: t.blockRanges(),
      bounds: t.bounds(),
    };

    t.free();

    return mesh;
  } catch (error) {
    // A trap: the module made again for the next tiles, this one left to the main thread
    if (recoverFromTrap(error)) return undefined;

    throw error;
  }
};
