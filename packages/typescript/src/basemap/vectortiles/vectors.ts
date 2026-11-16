/**
 * The vector layer of a vector basemap (`VectorTiles.vectors`): its fills, lines and buildings cut by the workers
 * into geometry the engine draws, the tiles following the view, and how its style layers are read for the engine.
 */

import { tilesetCoverage } from '../../data/tileset.ts';
import type { Icons } from '../../layers/icons.ts';
import type { RasterLayer } from '../../layers/raster.ts';
import type { VectorLayer, VectorSublayer } from '../../layers/vectors.ts';
import type { Drape, Placement, Quality, Tiles3dOptions } from '../../types.ts';
import { latitude, longitude } from '../../util/geo.ts';
import type { RoofMode } from '../../util/roofs.ts';
import { FLOATS, STYLE } from '../../util/style-floats.ts';
import type { BasemapWork, Priority } from '../../workers/basemap/protocol.ts';
import { evaluate, isExpression, type Json, type StyleLayer, vectorKind, zoomOnly } from '../vectorstyle.ts';
import type { Renderer, VectorTilesContext } from './context.ts';
import { TileRequests } from './requests.ts';
import { nearPriority, parseTileKey, replaced, type TileTriple, tileKey, tileTriples } from './tiles.ts';

/** The deepest level `vectors()` cuts its tiles at: past the source's deepest level, its tiles cut again into deeper
 * ones (overzoom, as MapLibre does) down to level 18, their styles those of their level, smaller tiles
 * drawn in a closer view; past it, the tiles of that level stretched */
const OVERZOOM_LEVEL = 18;

/** The deepest level of the tiles of `vectors()` over a source whose deepest is `maxzoom` */
const deepestLevel = (maxzoom: number): number => Math.max(maxzoom, OVERZOOM_LEVEL);

/** A layout or paint value at a zoom, whatever the feature (an expression evaluated) */
const atZoom = (value: Json | undefined, zoom: number): unknown =>
  isExpression(value) ? evaluate(value, { zoom, properties: {}, type: 'Unknown' }) : value;

/**
 * A `line-dasharray` as the engine takes it: two dashes and gaps in line widths (an odd count repeated, as the
 * canvas's `setLineDash`; past four, the first four), zeros for a solid line
 */
/** The pixels of the tiles a vector style's fills and lines are draped by over the relief, per quality (`vectors`): the
 * low quality's a quarter of the texels, its pool 33 MB lighter */
const DRAPED_TILES: Record<Exclude<Quality, 'high'>, number> = { medium: 512, low: 256 };
/** The style layers draped (its fills, lines, background), the others (blocks, circles) drawn as geometry */
const DRAPED_TYPES: ReadonlySet<string> = new Set(['fill', 'line', 'background']);

export const dashes = (value: Json | undefined, zoom: number): [number, number, number, number] => {
  const v = atZoom(value, zoom);
  const list = Array.isArray(v) ? v.map(Number).filter((d) => Number.isFinite(d) && d >= 0) : [];
  const even = list.length % 2 === 1 ? [...list, ...list] : list;
  const [a = 0, b = 0, c = 0, d = 0] = even.length >= 2 && even.some((x) => x > 0) ? even : [];

  return [a, b, c, d];
};

/** Whether a style layer draws streets, which glow at night: its id names a road (OpenMapTiles' styles, PLAN IGN's),
 * not its casing, a railway, a path or a tunnel */
export const isStreet = (layer: StyleLayer): boolean =>
  /road|highway|street|motorway|trunk|primary|secondary|tertiary|minor|routier/i.test(layer.id) &&
  !/casing|outline|rail|path|track|ferry|tunnel|pier|area|pattern|label/i.test(layer.id);

/** A `line-cap` as the engine draws it, at the camera's zoom (MapLibre's default: butt) */
const lineCap = (value: Json | undefined, zoom: number): 'butt' | 'round' | 'square' => {
  const v = atZoom(value, zoom);

  return v === 'round' || v === 'square' ? v : 'butt';
};

/** A `line-join` as the engine draws it, at the camera's zoom (MapLibre's default: miter) */
const lineJoin = (value: Json | undefined, zoom: number): 'miter' | 'bevel' | 'round' => {
  const v = atZoom(value, zoom);

  return v === 'round' || v === 'bevel' ? v : 'miter';
};

/** A `line-miter-limit` at the camera's zoom (MapLibre's default: 2) */
const miterLimit = (value: Json | undefined, zoom: number): number => {
  const v = Number(atZoom(value, zoom) ?? 2);

  return Number.isFinite(v) ? v : 2;
};

/** A tile's styles with their patterns placed: each feature's pattern, as its index past one into `names`
 * (`STYLE.fillPattern`, `STYLE.linePattern`), replaced by its image's place in the icon atlas (texels) and pixel
 * ratio; none if the atlas has no such image; the atlas uploaded */
export const placePatterns = (
  styles: Float32Array,
  names: readonly string[] | undefined,
  icons: Icons,
  prefix: string,
): Float32Array => {
  if (!names?.length) return styles;
  // Thousands of features a tile: a loop
  for (let f = 0; f + FLOATS <= styles.length; f += FLOATS) {
    const fill = styles[f + STYLE.fillPattern] ?? 0;
    const line = styles[f + STYLE.linePattern] ?? 0;
    const index = fill > 0 ? fill : line;

    if (index <= 0) continue;

    const icon = icons.get(prefix + (names[index - 1] ?? ''));
    const place = icon ? [icon.x, icon.y, icon.width, icon.height] : [0, 0, 0, 0];
    const ratio = icon?.pixelRatio ?? 0;

    if (fill > 0) styles.set([...place, ratio], f + STYLE.size + 4);
    else {
      styles.set(place, f + STYLE.second);
      styles[f + STYLE.patternRatio] = ratio;
    }
  }
  icons.flush();

  return styles;
};

/** The paint properties of the patterns `vectors()` draws, whose images come from the style's sprite */
const PATTERNS = ['fill-pattern', 'background-pattern', 'line-pattern', 'fill-extrusion-pattern'];

/** A `fill-translate` or `line-translate` at the camera's zoom (CSS pixels; none if it is not two numbers) */
export const translation = (value: Json | undefined, zoom: number): [number, number] => {
  const v = atZoom(value, zoom);
  const [x, y] = Array.isArray(v) ? v.map(Number) : [];

  return Number.isFinite(x) && Number.isFinite(y) ? [x ?? 0, y ?? 0] : [0, 0];
};

/** The options of `VectorTiles.vectors` */
export interface VectorsOptions extends Placement {
  layers?: (layer: StyleLayer) => boolean;
  streets?: (layer: StyleLayer) => boolean;
  /** The buildings' roofs: from their data (`roof:shape`, `roof:height`; flat without, the default), generated from
   * their outline where they have none (hipped, gabled or mansard by size and shape), or all flat */
  roofs?: RoofMode;
  /** The buildings' walls show their windows: glass by day, some lit at night (default false: only the lit ones) */
  facades?: boolean;
  /** A raster layer draped on the buildings' roofs (`setDrape`): an ortho on the city; on the 3D buildings too */
  drape?: Drape | undefined;
  /**
   * 3D buildings in place of the style's raised ones where they have some: a 3D Tiles tileset (`batiments3d()`: the
   * IGN's Bâtiments 3D over France) drawn with the layer, removed and moved with it (its `companions`); the style's
   * buildings left out where the tileset's children cover (their boxes, read from its `tileset.json`, a child that is
   * a tileset of its own read when a tile meets it), kept elsewhere; their walls' windows with `facades`
   */
  buildings3d?: Tiles3dOptions;
}

export const vectors = (context: VectorTilesContext, options: VectorsOptions = {}): VectorLayer => {
  const { map } = context;
  const { layers = () => true, streets = isStreet, before, roofs = 'data', facades = false } = options;
  const vector = map.addVectorLayer(before);
  // The 3D buildings over the layer's ground, and where they stand
  const buildings = options.buildings3d && map.addTiles3d({ ...options.buildings3d, ...(before && { before }) });
  const coverage = options.buildings3d && tilesetCoverage(options.buildings3d.url);

  if (buildings) vector.companions.push(buildings);
  vector.buildings3d = buildings;
  vector.setFacades(facades);
  if (options.drape) vector.setDrape(options.drape);
  const state: {
    renderer: Promise<Renderer>;
    /** The style layers as the application changed them (`setPaintProperty`…): a copy, its style left as it is */
    own?: StyleLayer[];
    /** Bumped by each update: only the last one drops the tiles out of its view */
    update: number;
    /** Bumped by each restyle: a tile cut under an older style is restyled once it is there */
    style: number;
    /** The tiles of the last update's view (z, x, y each), which the next one's holds to */
    inView: Uint32Array;
  } = {
    renderer: context.renderer((l) => vectorKind(l) !== undefined && layers(l), []),
    update: 0,
    style: 0,
    inView: new Uint32Array(),
  };

  state.renderer.catch(() => undefined);

  /** The style's sprites among the map's icons, if a layer drawn has a pattern: waited for before the first tiles */
  const sprites = context.ready
    .then(({ style }) =>
      style.layers.some((l) => layers(l) && PATTERNS.some((k) => l.paint?.[k] !== undefined))
        ? context.addSprites()
        : undefined,
    )
    .catch(() => undefined);
  const placed = (styles: Float32Array, names: readonly string[] | undefined) =>
    placePatterns(styles, names, map.icons, context.iconPrefix);
  context.layers.push(vector);

  const sublayers = (list: StyleLayer[]): VectorSublayer[] => {
    const zoom = map.getCamera().zoom;

    return list.map((l) => ({
      id: l.id,
      sourceLayer: l['source-layer'],
      kind: vectorKind(l) ?? 'fill',
      minZoom: l.minzoom ?? 0,
      maxZoom: l.maxzoom ?? 24,
      visible: l.layout?.visibility !== 'none',
      opacity: zoomOnly(l.paint?.[`${l.type}-opacity`], 1) ?? 1,
      cap: lineCap(l.layout?.['line-cap'], zoom),
      join: lineJoin(l.layout?.['line-join'], zoom),
      miterLimit: miterLimit(l.layout?.['line-miter-limit'], zoom),
      translate: translation(l.paint?.[`${l.type}-translate`], zoom),
      translateAnchor: l.paint?.[`${l.type}-translate-anchor`] === 'viewport' ? 'viewport' : 'map',
      patterned: l.paint?.['fill-pattern'] !== undefined || l.paint?.['background-pattern'] !== undefined,
      lit: l.type === 'line' && streets(l),
      dash: l.type === 'line' ? dashes(l.paint?.['line-dasharray'], zoom) : [0, 0, 0, 0],
    }));
  };

  /**
   * Over the relief at the medium and low qualities, its fills and lines drawn into raster tiles draped on the ground
   * (`raster`, the style layers as `list` has them) in place of their geometry: some a sixth of their GPU time over
   * the Alps tilted (13.6 ms a frame as geometry, 1.7 draped), for the draped tiles' pool (82 MB at 512 pixels, 49 at
   * the low quality's 256); made again as the list, the quality or the relief change
   */
  const draping: { list?: StyleLayer[]; size?: number | undefined; raster?: RasterLayer | undefined } = {};
  const drape = (list: StyleLayer[]): boolean => {
    const quality = map.getQuality();
    const size = map.hasRelief && quality !== 'high' ? DRAPED_TILES[quality] : undefined;

    if (draping.list === list && draping.size === size) return false;
    draping.list = list;
    draping.size = size;

    const flat = list.filter((l) => DRAPED_TYPES.has(l.type));
    const was = draping.raster !== undefined;

    // The one before out of the tiles' layers too (the layer removes it)
    if (draping.raster) context.layers.splice(context.layers.indexOf(draping.raster), 1);
    draping.raster = size && flat.length ? context.drape(flat, size) : undefined;
    vector.setDraped(draping.raster);

    // Draped or no longer: the tiles cut again, with their fills and lines or without (the style list itself kept)
    if (was === (draping.raster !== undefined)) return false;
    state.own ??= list;
    state.style++;
    state.renderer = state.renderer.then(({ key }) => context.renderer(() => false, cut(list), key));
    vector.recut?.();

    return true;
  };
  /** The style layers the workers cut the tiles under: draped, the fills' and lines' features left out (their
   * sublayers kept, numbered as the style's) */
  const cut = (list: StyleLayer[]): StyleLayer[] =>
    draping.raster ? list.map((l) => (l.type === 'fill' || l.type === 'line' ? { ...l, filter: false } : l)) : list;

  /** The tiles held or asked for, by `z/x/y` */
  const requests = new TileRequests();
  /** A tile's geometry, or its styles alone, asked of the worker of its tile of the source's level (which keeps the
   * decoded tile its deeper tiles are cut from) */
  const ask = async (
    { key, maxzoom }: { key: string; maxzoom: number },
    [z, x, y]: TileTriple,
    styles: boolean,
    priority: Priority,
    signal?: AbortSignal,
  ) => {
    const d = Math.max(0, z - maxzoom);
    // Where the 3D buildings stand over the source's tile the worker cuts (none known: the style's buildings kept)
    const n = 2 ** (z - d);
    const [tx, ty] = [Math.floor(x / 2 ** d), Math.floor(y / 2 ** d)];
    const covered = await coverage
      ?.within([longitude(tx / n), latitude((ty + 1) / n), longitude((tx + 1) / n), latitude(ty / n)])
      .catch(() => undefined);
    const work: BasemapWork = {
      type: 'vectors',
      key,
      z,
      x,
      y,
      deepest: deepestLevel(maxzoom),
      roofs,
      ...(covered?.length ? { covered } : {}),
      priority,
    };

    // The geometry made ready for the GPU in the workers, with the prisms the relief needs
    return context.request(
      z - d,
      Math.floor(x / 2 ** d),
      Math.floor(y / 2 ** d),
      styles ? { ...work, styles } : { ...work, prism: map.hasRelief },
      signal,
    );
  };

  // The workers tessellate the tiles (the main thread only uploads them), once they know the module
  context.broadcast({ type: 'tess', url: map.tessUrl });
  /** Asks the workers again for the styles of a tile held, under the current style; the tile's geometry stays as it
   * is */
  const restyleTile = async (renderer: { key: string; maxzoom: number }, k: string) => {
    const r = await ask(renderer, parseTileKey(k), true, 'auto').catch(() => undefined);

    if (r && 'styles' in r) vector.setTileStyles(k, placed(r.styles, r.patterns));
  };
  /** The tiles drawn out of the last update's view (`generation`) whose ground its tiles now all cover: gone at once,
   * not once the whole view is there (two levels drawn over each other meanwhile, through a zoom) */
  const release = (generation: number) => {
    if (context.destroyed() || generation !== state.update) return;

    const view = tileTriples(state.inView);
    const keys = new Set(view.map((t) => tileKey(...t)));
    const drawn = new Set(vector.tileKeys);

    drawn.forEach((k) => {
      if (keys.has(k) || !replaced(parseTileKey(k), view, drawn)) return;
      requests.drop(k);
      vector.removeTile(k);
    });
  };
  const update = async () => {
    if (context.destroyed()) return;

    const generation = ++state.update;
    // The style the tiles are cut under: that of the renderer awaited, a restyle meanwhile (a paint property set as the
    // style loads) asking their styles again once they are there
    const style = state.style;
    const { key, maxzoom, layers: list } = await state.renderer;

    await sprites;

    vector.setSublayers(sublayers(state.own ?? list));
    // Draped or no longer: the tiles cut again by the update that sets off (`recut`), not under this one's renderer
    if (drape(state.own ?? list)) return;

    state.inView = map.engine.vectorTilesInView(0, deepestLevel(maxzoom), map.quality.reach, state.inView);

    const wanted = tileTriples(state.inView);
    const keys = new Set(wanted.map((t) => tileKey(...t)));
    const loads = wanted.flatMap((t, index) => {
      const k = tileKey(...t);

      // Held out of view since it was last shown: shown again as it is
      if (requests.has(k) || vector.restoreTile(k)) return [];

      return [
        requests.ask(
          k,
          (signal) => ask({ key, maxzoom }, t, false, nearPriority(index, 'high', 'auto'), signal),
          async (r) => {
            if (!('vectors' in r)) return;
            await vector.setTile(k, { ...r.vectors, styles: placed(r.vectors.styles, r.vectors.patterns) });
            release(generation);
            // Cut under a style changed since: its styles asked for again
            if (style !== state.style) await restyleTile(await state.renderer, k);
          },
        ),
      ];
    });
    // Out of view: those still asked for go at once, those drawn once their replacements are there (no hole). The
    // drawn ones are those the engine shows, held or not (a recut forgets what it held, not what is drawn)
    const drop = (drawn: boolean) => {
      const shown = new Set(vector.tileKeys);
      const known = new Set([...requests.keys(), ...(drawn ? shown : [])]);

      known.forEach((k) => {
        if (keys.has(k) || shown.has(k) !== drawn) return;
        requests.drop(k);
        vector.removeTile(k);
      });
    };

    drop(false);
    release(generation);
    // Every tile of the view, those an earlier update asked for too: a tile out of view stays drawn until all of them
    // are there
    await Promise.all([...loads, requests.answered(keys)]);
    // A later update (the view moved again meanwhile) drops for its own view: these keys are no longer the view
    if (!context.destroyed() && generation === state.update) drop(true);
  };
  const refresh = () => {
    update().catch(() => undefined);
  };
  /** The style layers changed: the workers' copy, then the styles of the tiles held */
  const restyle = async (list: StyleLayer[]) => {
    state.own = list;
    state.style++;
    state.renderer = state.renderer.then(({ key }) => context.renderer(() => false, cut(list), key));
    vector.forgetParked();

    const renderer = await state.renderer;

    vector.setSublayers(sublayers(list));
    drape(list);
    await Promise.all(vector.tileKeys.map((k) => restyleTile(renderer, k)));
  };

  vector.restyle = (id, group, name, value) => {
    state.renderer
      .then(({ layers: list }) => {
        const next = (state.own ?? list).map((l) =>
          l.id === id ? { ...l, [group]: { ...l[group], [name]: value } } : l,
        );

        // Visibility and dashes are the engine's: the tiles stay as they are
        if ((group === 'layout' && name === 'visibility') || name === 'line-dasharray') {
          state.own = next;
          vector.setSublayers(sublayers(next));
          drape(next);

          return undefined;
        }
        // An outline added or taken away: a feature more or less in each tile, cut again
        if (name === 'fill-outline-color' || name === 'fill-antialias') {
          state.own = next;
          state.style++;
          state.renderer = state.renderer.then(({ key }) => context.renderer(() => false, cut(next), key));
          vector.setSublayers(sublayers(next));
          drape(next);
          vector.recut?.();

          return undefined;
        }

        return restyle(next);
      })
      .catch(() => undefined);
  };
  vector.recut = () => {
    vector.forgetParked();
    requests.abortAll();
    refresh();
  };
  vector.refresh = refresh;
  vector.styled = state.renderer.then(({ layers: list }) => {
    if (!context.destroyed()) vector.setSublayers(sublayers(state.own ?? list));
  });
  // Reported by the style's `ready`
  vector.styled.catch(() => undefined);

  // While the camera moves, the tiles follow it (as the labels do: a long drag or flight does not leave the view of
  // its start drawn)
  context.followView(vector, update, requests, update);

  return vector;
};
