/**
 * The labels of a vector basemap (`VectorTiles.labels`): the label candidates the workers list for each vector tile in
 * view, shaped in the page once per tile, placed by the engine in a symbol layer of their own.
 */

import { ExtrusionLayerBase } from '../../city/extrusions.ts';
import type { Feature, Size } from '../../data/features.ts';
import type { BasemapWork } from '../../decoding/basemap/protocol.ts';
import type { Layer } from '../../layers/layers.ts';
import type { Json, LabelCandidate, StyleLayer } from '../../style/vectorstyle.ts';
import type { Anchor } from '../../ui/overlay.ts';
import { isRecord } from '../../util/guards.ts';
import { Lru } from '../../util/lru.ts';
import { clamp } from '../../util/math.ts';
import type { SymbolLayer } from '../symbols.ts';
import { VectorLayerBase } from '../vectors.ts';
import type { VectorTilesContext } from './context.ts';
import { styleFonts } from './style.ts';
import { MAX_TILES, nearPriority, parseTileKey, tileKey, tilesAround, tileTriples } from './tiles.ts';

/** Pause before the labels of tiles that failed are asked for again, when no move brings an update (ms) */
const RETRY_LABELS_MS = 3000;

/** Milliseconds between two updates of the labels while the camera moves */
const LABELS_MOVE_REFRESH_MS = 250;

/** Vector tiles' labels kept, shaped, the least recently used dropped past it */
const CACHED_TILES = 256;

/** Text or icon size of a style (a number, legacy stops, or the stops of a zoom expression made by the worker) as a
 * size for the symbol layer */
export const size = (value: Json, fallback = 16): Size => {
  const stop = (s: Json): [number, number] => {
    const [z, v] = Array.isArray(s) ? s : [];

    return [Number(z), Number(v)];
  };

  if (typeof value === 'number') return value;
  if (Array.isArray(value) && value.length > 0 && value.every(Array.isArray)) return value.map(stop);
  if (isRecord(value) && Array.isArray(value.stops)) return value.stops.map(stop);

  return fallback;
};

/** The anchors of the symbol layer */
const ANCHORS: ReadonlySet<string> = new Set<Anchor>([
  'center',
  'top',
  'bottom',
  'left',
  'right',
  'top-left',
  'top-right',
  'bottom-left',
  'bottom-right',
]);

const isAnchor = (value: string | undefined): value is Anchor => value !== undefined && ANCHORS.has(value);

/** A style's anchor (`text-anchor`, `icon-anchor`) for the symbol layer: `center` if it is none */
const anchor = (value: string | undefined): Anchor => (isAnchor(value) ? value : 'center');

/** The labels of a vector tile: features by style layer (its index in the style), the higher layers first */
type TileLabels = [layer: number, features: Feature<LabelCandidate>[]][];

/** Where a candidate is labelled: the line around a text that follows it, a short line along a line's direction (its
 * middle the anchor), or its point */
const geometryOf = (p: LabelCandidate): Feature<LabelCandidate>['geometry'] => {
  const { path, along } = p;

  if (path) {
    return {
      type: 'LineString',
      coordinates: Array.from({ length: path.length / 2 }, (_, i) => [path[i * 2] ?? 0, path[i * 2 + 1] ?? 0]),
    };
  }
  if (along) {
    return {
      type: 'LineString',
      coordinates: [
        [p.lon - along[0] / 2, p.lat - along[1] / 2],
        [p.lon + along[0] / 2, p.lat + along[1] / 2],
      ],
    };
  }

  return { type: 'Point', coordinates: [p.lon, p.lat] };
};

/** A tile's label candidates as features, by style layer */
export const tileLabels = (candidates: readonly LabelCandidate[]): TileLabels => {
  const byLayer = new Map<number, Feature<LabelCandidate>[]>();

  candidates.forEach((p) => {
    const feature: Feature<LabelCandidate> = {
      type: 'Feature',
      properties: p,
      geometry: geometryOf(p),
    };
    const list = byLayer.get(p.layer);

    if (list) list.push(feature);
    else byLayer.set(p.layer, [feature]);
  });

  return [...byLayer].sort((a, b) => b[0] - a[0]);
};

/** The key of a vector tile's labels: `z/x/y`, then `@zoom` when they are those of a deeper zoom than the tile's */
const labelsKey = (z: number, x: number, y: number, zoom: number): string =>
  `${tileKey(z, x, y)}${zoom > z ? `@${zoom}` : ''}`;

/** Whether a layer of the basemap raises its buildings: its extrusions, or a style layer `fill-extrusion` of its
 * vectors shown */
const raisesBuildings = (layer: Layer): boolean =>
  layer instanceof ExtrusionLayerBase ||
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

export const labels = (context: VectorTilesContext, options: LabelsOptions = {}): SymbolLayer<LabelCandidate> => {
  const { map } = context;
  const { layers = () => true, maxTiles = MAX_TILES } = options;
  const symbol = map.addSymbols<LabelCandidate>({
    data: [],
    text: (p) => p.text,
    font: (p) => p.font,
    size: (p) => size(p.size),
    color: (p) => p.color,
    haloColor: (p) => p.haloColor,
    haloWidth: (p) => p.haloWidth,
    anchor: (p) => anchor(p.anchor),
    offset: (p) => p.offset,
    maxWidth: (p) => p.maxWidth,
    lineHeight: (p) => p.lineHeight,
    overlap: (p) => p.overlap,
    placement: (p) => (p.textAlong ? 'line' : 'point'),
    textOptional: (p) => p.textOptional === true,
    icon: (p) => (p.icon ? context.iconPrefix + p.icon.image : ''),
    iconSize: (p) => size(p.icon?.size ?? 1, 1),
    iconAnchor: (p) => anchor(p.icon?.anchor),
    iconOffset: (p) => p.icon?.offset ?? [0, 0],
    iconRotate: (p) => p.icon?.rotate ?? 0,
    iconRotationAlignment: (p) => p.icon?.alignment ?? 'viewport',
    iconOverlap: (p) => p.icon?.overlap ?? false,
    iconOptional: (p) => p.icon?.optional ?? false,
    iconTextFit: (p) => p.icon?.fit ?? 'none',
    iconTextFitPadding: (p) => p.icon?.padding ?? [0, 0, 0, 0],
    iconColor: (p) => p.icon?.color ?? '#000',
    iconOpacity: (p) => p.icon?.opacity ?? 1,
  });

  symbol.repeatTexts((p) => p.repeat ?? 0);
  map.keepOnTop(symbol);
  context.layers.push(symbol);

  const renderer = context.ready.then(async ({ style }) => {
    // The style's fonts from its own glyphs
    if (style.glyphs) map.glyphs.register(style.glyphs, styleFonts(style));

    // Its icons from its sprites, before the first labels
    const icons = style.layers.some((l) => l.type === 'symbol' && l.layout?.['icon-image'] !== undefined);

    if (icons) await context.addSprites();

    // With the buildings: a label in one stands on its roof
    return context.renderer((l) => (l.type === 'symbol' && layers(l)) || l.type === 'fill-extrusion', []);
  });

  renderer.catch(() => undefined);

  /** The labels of the tiles, as features by style layer, the higher layers first: each list is given to the symbol
   * layer as a group, shaped once while the tile is kept */
  const tiles = new Lru<string, Promise<TileLabels>>(CACHED_TILES);
  let generation = 0;
  /** The tiles whose labels are shown */
  let shown = '';
  /** The update asked again after tiles failed */
  let retry = 0;
  /** The labels hidden by the buildings the basemap raises, those in one standing on its roof */
  let occluded = false;
  const update = async () => {
    if (context.destroyed()) return;

    const { key, maxzoom } = await renderer;
    const others = context.layers.filter((l) => l !== symbol);

    // Its vectors' style layers known first
    await Promise.all(others.map((l) => (l instanceof VectorLayerBase ? l.styled : undefined)));

    const raised = options.occluded ?? others.some(raisesBuildings);

    if (raised !== occluded) {
      occluded = raised;
      symbol.setStyle({ occluded, height: occluded ? (p) => p.height ?? 0 : 0 });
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
          (r) => tileLabels('labels' in r ? r.labels : []),
          () => {
            // A network error is not kept: the tile is asked for again on the next update
            tiles.delete(k);

            return [];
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

    // The labels of the higher style layers first: they win the collisions; for each style layer, the tiles nearest
    // to the center first
    const layerIds = [...new Set(lists.flatMap((list) => list.map(([layer]) => layer)))].sort((a, b) => b - a);
    const groups = layerIds.flatMap((layer) =>
      lists.map((list) => list.find(([l]) => l === layer)?.[1]).filter((group) => group !== undefined),
    );

    symbol.setGroups(groups);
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
