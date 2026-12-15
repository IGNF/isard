/**
 * The labels of a vector basemap (`VectorTiles.labels`): the labels of each vector tile in view, made by the workers'
 * vector tiles module (their texts shaped, their icons laid out, `isard_layers::labels::tile`), their glyphs and icons
 * placed in the map's atlases here, placed by the engine in a symbol layer of their own.
 */

import { ExtrusionLayer } from '../../city/extrusions.ts';
import type { BasemapWork, TileLabelArrays } from '../../decoding/basemap/protocol.ts';
import type { Layer } from '../../layers/layers.ts';
import type { StyleLayer } from '../../style/vectorstyle.ts';
import { Lru } from '../../util/lru.ts';
import { clamp } from '../../util/math.ts';
import { GLYPHS_URL, type Glyphs } from '../glyphs.ts';
import type { Icons } from '../icons.ts';
import type { Labels, SymbolLayer } from '../symbols.ts';
import { VectorLayerBase } from '../vectors.ts';
import type { VectorTilesContext } from './context.ts';
import { MAX_TILES, nearPriority, parseTileKey, tileKey, tilesAround, tileTriples } from './tiles.ts';

/** Pause before the labels of tiles that failed are asked for again, when no move brings an update (ms) */
const RETRY_LABELS_MS = 3000;

/** Milliseconds between two updates of the labels while the camera moves */
const LABELS_MOVE_REFRESH_MS = 250;

/** Vector tiles' labels kept, the least recently used dropped past it */
const CACHED_TILES = 256;

/** Numbers per quad of a label (`QUAD_FLOATS`): its label's index, its place (4), its atlas coordinates (u0, v0, u1,
 * v1), its scale (negative: an icon's), its turn */
const QUAD = 11;

/** Numbers per label style (`LABEL_FLOATS`) */
const STYLE = 39;

/** A tile's labels with their quads at their places in the map's atlases, and where each label's path starts */
interface PlacedTile extends TileLabelArrays {
  pathStarts: number[];
}

/** A tile's quads moved to the atlases: a glyph's from its name to its place in the glyph atlas (its bitmap placed
 * there first), an icon's by its image's place in the icon atlas; a glyph or an image not there keeps no area */
const placed = (tile: TileLabelArrays, glyphs: Glyphs, icons: Icons, iconPrefix: string): PlacedTile => {
  glyphs.placeBitmaps(tile.fonts, tile.glyphs, tile.bitmaps);

  const images = tile.icons.map((name) => icons.get(iconPrefix + name));
  const { quads } = tile;

  for (let q = 0; q < quads.length; q += QUAD) {
    const icon = (quads[q + 9] ?? 0) < 0;
    const at = icon
      ? images[tile.labelIcons[quads[q] ?? 0] ?? -1]
      : glyphs.bitmapPlace(tile.fonts[quads[q + 6] ?? 0] ?? '', quads[q + 5] ?? 0);

    if (!at) {
      quads[q + 3] = 0;
      quads[q + 4] = 0;
      continue;
    }

    // An icon's texels from its image's corner; a glyph's from its code point and font number to its place
    const [dx, dy] = icon ? [at.x, at.y] : [at.x - (quads[q + 5] ?? 0), at.y - (quads[q + 6] ?? 0)];

    quads[q + 5] = (quads[q + 5] ?? 0) + dx;
    quads[q + 6] = (quads[q + 6] ?? 0) + dy;
    quads[q + 7] = (quads[q + 7] ?? 0) + dx;
    quads[q + 8] = (quads[q + 8] ?? 0) + dy;
  }
  icons.flush();

  const pathStarts: number[] = [];

  for (let p = 0; pathStarts.length < tile.layers.length; p += 2 + 2 * (tile.paths[p] ?? 0)) pathStarts.push(p);

  return { ...tile, pathStarts };
};

/**
 * The labels of the tiles in one list for the symbol layer: the higher style layers first (they win the collisions),
 * and for each style layer the tiles nearest the center first (`tiles` in that order; each tile's labels already
 * by style layer, the higher first); the icons' quads under the glyphs'
 */
const joined = (tiles: readonly PlacedTile[]): Labels => {
  // Each label's new index, in the order they are placed: each tile's labels of a style layer follow each other (a
  // tile's labels are by style layer, the higher first), so one cursor a tile walks them once
  const order: [tile: number, label: number][] = [];
  const layers = [...new Set(tiles.flatMap((t) => [...t.layers]))].sort((a, b) => b - a);
  const cursors = tiles.map(() => 0);

  layers.forEach((layer) => {
    tiles.forEach((t, k) => {
      let label = cursors[k] ?? 0;

      for (; label < t.layers.length && t.layers[label] === layer; label++) order.push([k, label]);
      cursors[k] = label;
    });
  });

  const index = tiles.map((t) => new Int32Array(t.layers.length));
  let pathLength = 0;

  order.forEach(([k, label], i) => {
    const t = tiles[k];
    const list = index[k];

    if (!t || !list) return;
    list[label] = i;
    pathLength += 2 + 2 * (t.paths[t.pathStarts[label] ?? 0] ?? 0);
  });

  const anchors = new Float64Array(order.length * 2);
  const boxes = new Float32Array(order.length * 4);
  const styles = new Float32Array(order.length * STYLE);
  const paths = new Float64Array(pathLength);
  let pathAt = 0;

  order.forEach(([k, label], i) => {
    const t = tiles[k];

    if (!t) return;
    anchors.set(t.anchors.subarray(label * 2, label * 2 + 2), i * 2);
    boxes.set(t.boxes.subarray(label * 4, label * 4 + 4), i * 4);
    styles.set(t.styles.subarray(label * STYLE, label * STYLE + STYLE), i * STYLE);

    const start = t.pathStarts[label] ?? 0;
    const path = t.paths.subarray(start, start + 2 + 2 * (t.paths[start] ?? 0));

    paths.set(path, pathAt);
    pathAt += path.length;
  });

  const quads = new Float32Array(tiles.reduce((n, t) => n + t.quads.length, 0));
  let at = 0;

  // The icons first, then the glyphs, each quad numbered as its label now is
  [true, false].forEach((icons) => {
    tiles.forEach((t, k) => {
      for (let q = 0; q < t.quads.length; q += QUAD) {
        if ((t.quads[q + 9] ?? 0) < 0 !== icons) continue;
        quads.set(t.quads.subarray(q, q + QUAD), at);
        quads[at] = index[k]?.[t.quads[q] ?? 0] ?? 0;
        at += QUAD;
      }
    });
  });

  return { anchors, boxes, styles, quads, paths };
};

/** The labels' style as broadcast to the workers (`isard_layers::vector_tiles::task::TaskStyle`): no layer drawn, the
 * style's `symbol` layers shown and its `fill-extrusion` ones, its glyphs and its sprites' index */
const labelsStyle = (
  tiles: string,
  maxzoom: number,
  glyphs: string,
  layers: readonly StyleLayer[],
  sprite: Record<string, unknown>,
): Uint8Array =>
  new TextEncoder().encode(
    JSON.stringify({ tiles, maxzoom, roofs: 'flat', layers: [], labels: { glyphs, roofs: false, layers, sprite } }),
  );

/** The key of a vector tile's labels: `z/x/y`, then `@zoom` when they are those of a deeper zoom than the tile's */
const labelsKey = (z: number, x: number, y: number, zoom: number): string =>
  `${tileKey(z, x, y)}${zoom > z ? `@${zoom}` : ''}`;

/** Whether a layer of the basemap raises its buildings: its extrusions, or a style layer `fill-extrusion` of its
 * vectors shown */
const raisesBuildings = (layer: Layer): boolean =>
  layer instanceof ExtrusionLayer ||
  (layer instanceof VectorLayerBase &&
    layer.getStyle().layers.some((l) => l.type === 'fill-extrusion' && l.layout?.visibility !== 'none'));

/** The options of `VectorTiles.labels` */
export interface LabelsOptions {
  layers?: (layer: StyleLayer) => boolean;
  maxTiles?: number;
  /** Hidden by the solids before them (the buildings, the trees, the models) and lifted onto the roofs (default: when
   * these tiles raise buildings; `true` for buildings raised by others, a `<VectorGeometry>` of the same style) */
  occluded?: boolean;
}

export const labels = (context: VectorTilesContext, options: LabelsOptions = {}): SymbolLayer => {
  const { map } = context;
  const { layers = () => true, maxTiles = MAX_TILES } = options;
  const symbol = map.addSymbols({ data: [] });

  map.keepOnTop(symbol);
  context.layers.push(symbol);

  const key = context.taskKey();
  const ready = context.ready.then(async ({ style, tiles, maxzoom }) => {
    // Its icons from its sprites, before the first labels: in the map's icon atlas, their index for the workers
    const icons = style.layers.some((l) => l.type === 'symbol' && l.layout?.['icon-image'] !== undefined);
    const sprites = icons ? await context.loadSprites(style.sprite) : [];

    if (icons) await context.addSprites();

    // With the buildings: a label in one stands on its roof
    const shown = style.layers.filter((l) => (l.type === 'symbol' && layers(l)) || l.type === 'fill-extrusion');
    const index = Object.assign({}, ...sprites.map((s) => s.icons));

    context.broadcast({
      type: 'vectorStyle',
      key,
      version: 0,
      style: labelsStyle(tiles, maxzoom, style.glyphs ?? GLYPHS_URL, shown, index),
    });

    return { maxzoom };
  });

  ready.catch(() => undefined);

  /** The labels of the tiles, by style layer, the higher layers first, at their places in the atlases */
  const tiles = new Lru<string, Promise<PlacedTile | undefined>>(CACHED_TILES);
  let generation = 0;
  /** The tiles whose labels are shown */
  let shown = '';
  /** The update asked again after tiles failed */
  let retry = 0;
  /** The labels hidden by the buildings the basemap raises, those in one standing on its roof */
  let occluded = false;
  const update = async () => {
    if (context.destroyed()) return;

    const { maxzoom } = await ready;
    const others = context.layers.filter((l) => l !== symbol);

    // Its vectors' style layers known first
    await Promise.all(others.map((l) => (l instanceof VectorLayerBase ? l.styled : undefined)));

    const raised = options.occluded ?? others.some(raisesBuildings);

    if (raised !== occluded) {
      occluded = raised;
      symbol.setStyle({ occluded });
      // The labels asked again, with their heights or without
      tiles.clear();
      shown = '';
    }

    const run = ++generation;
    const camera = map.getCamera();
    const zoom = clamp(Math.floor(camera.zoom), 0, 24);
    const ground = context.ground();
    const groundTiles = ground && map.hasLayer(ground) ? tileTriples(map.engine.wantedTiles(ground.id)) : [];
    const keys: string[] = [];

    if (groundTiles.length > 0) {
      // The ground's tiles, the nearest first: a tile so many levels coarser than the finest in view has its
      // labels of a zoom as many under the view's, past the source's deepest level those of that level at the zoom
      const top = groundTiles.reduce((t, [z]) => Math.max(t, z), 0);

      groundTiles.forEach(([z, x, y]) => {
        if (keys.length >= maxTiles) return;

        const at = Math.max(0, zoom - (top - z));
        const tz = Math.min(at, maxzoom, z);
        const shift = 2 ** (z - tz);
        const key = labelsKey(tz, Math.floor(x / shift), Math.floor(y / shift), at);

        if (!keys.includes(key)) keys.push(key);
      });
    } else {
      const z = Math.min(zoom, maxzoom);
      const wanted = tilesAround(map, camera, z, maxTiles);

      // Past the source's deepest level, its tiles' labels at the zoom of the view (the layers of the deeper zooms)
      keys.push(...wanted.map(([x, y]) => labelsKey(z, x, y, zoom)));
    }

    // The same tiles as the labels shown: nothing to do
    const set = keys.join(' ');

    if (set === shown) return;

    const lists = await Promise.all(
      keys.map((k, index) => {
        const cached = tiles.get(k);

        if (cached) return cached;

        const [tile = '', deeper] = k.split('@');
        const [tz, x, y] = parseTileKey(tile);
        // The nearest tiles first: the others wait for the raster tiles
        const work: BasemapWork = {
          type: 'labels',
          key,
          z: tz,
          x,
          y,
          priority: nearPriority(index),
          ...(deeper === undefined ? {} : { zoom: Number(deeper) }),
          ...(occluded ? { roofs: true } : {}),
        };
        const p = context.request(tz, x, y, work).then(
          (r) => ('labels' in r ? placed(r.labels, map.glyphs, map.icons, context.iconPrefix) : undefined),
          () => {
            // A network error is not kept: the tile is asked for again on the next update
            tiles.delete(k);

            return undefined;
          },
        );

        // A bounded cache of tiles' labels, the least recently used dropped
        tiles.set(k, p);

        return p;
      }),
    );

    if (run !== generation || context.destroyed()) return;
    // A tile that failed is missing: the next update asks for it again, after a pause if no move brings one
    shown = keys.every((k) => tiles.has(k)) ? set : '';
    if (shown === '' && !retry) {
      retry = window.setTimeout(() => {
        retry = 0;
        refresh();
      }, RETRY_LABELS_MS);
    }

    symbol.setLabels(joined(lists.filter((list) => list !== undefined)));
  };
  // The style failed to load: reported by `ready`
  const refresh = () => {
    update().catch(() => undefined);
  };
  let timer = 0;
  const schedule = () => {
    if (timer) return;
    timer = window.setTimeout(() => {
      timer = 0;
      refresh();
    }, LABELS_MOVE_REFRESH_MS);
  };

  const [offMove, offEnd] = [map.on('move', schedule), map.on('moveend', refresh)];

  context.stopWith(symbol, () => {
    offMove();
    offEnd();
    clearTimeout(timer);
    clearTimeout(retry);
  });
  refresh();

  return symbol;
};
