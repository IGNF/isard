/**
 * The vector layer of a vector basemap (`VectorTiles.vectors`): its fills, lines and buildings cut by the workers
 * into geometry the engine draws, and how its style layers are read for the engine. The engine chooses the tiles of
 * the view at each frame (its streaming) and asks this layer's loader for them: the page only has them cut by its
 * workers and uploads them.
 */

import type { RoofMode } from '../../city/roofs.ts';
import { tilesetCoverage } from '../../city/tileset.ts';
import type { BasemapWork, Priority, TileVectors } from '../../decoding/basemap/protocol.ts';
import { evaluate, isExpression, type Json, type StyleLayer, vectorKind, zoomOnly } from '../../style/vectorstyle.ts';
import type { Drape, Placement, Quality, Tiles3dOptions } from '../../types.ts';
import { latitude, longitude } from '../../util/geo.ts';
import type { VectorTileLoader } from '../../wasm/isard_webgpu.js';
import type { Icons } from '../icons.ts';
import type { RasterLayer } from '../raster.ts';
import type { VectorLayer, VectorSublayer } from '../vectors.ts';
import type { Renderer, VectorTilesContext } from './context.ts';
import type { TileTriple } from './tiles.ts';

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

/** Whether a style layer has values the page evaluates at the camera's zoom (`line-cap`, `line-join`,
 * `line-miter-limit`, a translation, `line-dasharray`) given as expressions: sent again as the zoom changes */
const followsZoom = (layer: StyleLayer): boolean =>
  ['line-cap', 'line-join', 'line-miter-limit'].some((k) => isExpression(layer.layout?.[k])) ||
  [`${layer.type}-translate`, 'line-dasharray'].some((k) => isExpression(layer.paint?.[k]));

/** How far the camera's zoom moves before the values that follow it are sent again (`followsZoom`): the former
 * updates sent them every 250 ms while the camera moved */
const ZOOM_STEP = 0.1;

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

/** Where a tile's patterns (`names`, its styles pointing at them by index) are in the icon atlas, as the engine's
 * `setVectorTileStyles` takes them: five numbers each, x, y, width, height (texels) and pixel ratio, zeros for an image
 * the atlas does not have; the atlas uploaded */
export const patternPlaces = (names: readonly string[] | undefined, icons: Icons, prefix: string): Float32Array => {
  const places = Float32Array.from(
    (names ?? []).flatMap((name) => {
      const icon = icons.get(prefix + name);

      return icon ? [icon.x, icon.y, icon.width, icon.height, icon.pixelRatio ?? 0] : [0, 0, 0, 0, 0];
    }),
  );

  if (names?.length) icons.flush();

  return places;
};

/** The paint properties of the patterns `vectors()` draws, whose images come from the style's sprite */
const PATTERNS = ['fill-pattern', 'background-pattern', 'line-pattern', 'fill-extrusion-pattern'];

/** A `fill-translate` or `line-translate` at the camera's zoom (CSS pixels; none if it is not two numbers) */
export const translation = (value: Json | undefined, zoom: number): [number, number] => {
  const v = atZoom(value, zoom);
  const [x, y] = Array.isArray(v) ? v.map(Number) : [];

  return Number.isFinite(x) && Number.isFinite(y) ? [x ?? 0, y ?? 0] : [0, 0];
};

/** A style layer as the engine draws it, its values at the camera's `zoom`; `streets` says whether its lines glow */
export const sublayer = (l: StyleLayer, zoom: number, streets: (layer: StyleLayer) => boolean): VectorSublayer => ({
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
});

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
    /** Bumped by each restyle: a tile cut under an older style is restyled once it is there */
    style: number;
  } = {
    renderer: context.renderer((l) => vectorKind(l) !== undefined && layers(l), []),
    style: 0,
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
  const placed = (names: readonly string[] | undefined) => patternPlaces(names, map.icons, context.iconPrefix);
  context.layers.push(vector);

  const sublayers = (list: StyleLayer[]): VectorSublayer[] => {
    const zoom = map.getCamera().zoom;

    return list.map((l) => sublayer(l, zoom, streets));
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
    vector.recutTiles();

    return true;
  };
  /** The style layers the workers cut the tiles under: draped, the fills' and lines' features left out (their
   * sublayers kept, numbered as the style's) */
  const cut = (list: StyleLayer[]): StyleLayer[] =>
    draping.raster ? list.map((l) => (l.type === 'fill' || l.type === 'line' ? { ...l, filter: false } : l)) : list;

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
      tx,
      ty,
      // The source tile's bytes brought by the first tile cut from it the engine does not keep yet
      styles ? { ...work, styles } : { ...work, prism: map.hasRelief, withSource: !vector.hasSource([z - d, tx, ty]) },
      signal,
    );
  };

  /** Asks the workers again for the styles of tile `key` (`tile` its level, column and row), under the current
   * style; the tile's geometry stays as it is */
  const restyleTile = async (renderer: { key: string; maxzoom: number }, key: number, tile: TileTriple) => {
    const r = await ask(renderer, tile, true, 'auto').catch(() => undefined);

    if (r && 'styles' in r) vector.setTileStyles(key, tile, r.styles, placed(r.patterns));
  };

  /** The requests of the tiles the engine asked for, by its key, each aborted if the engine cancels it */
  const inFlight = new Map<number, AbortController>();

  /** Downloads tile `tile` and has it cut by the workers, then uploaded under the engine's key `key`; a failure told to
   * the engine, which asks for it again after a pause */
  const loadTile = async (key: number, tile: TileTriple, urgent: boolean) => {
    const controller = new AbortController();
    // A tile cut under a style changed meanwhile is restyled once it is there
    const style = state.style;

    inFlight.set(key, controller);
    try {
      const renderer = await state.renderer.catch((error: unknown) => {
        // The style failed (reported by `ready`): asked again later
        if (!controller.signal.aborted) vector.tileFailed(key);

        throw error;
      });

      await sprites;

      // The worker reports its own failures (a download, a trap of its module)
      const answer = await ask(renderer, tile, false, urgent ? 'high' : 'auto', controller.signal).catch(
        () => undefined,
      );

      if (controller.signal.aborted) return;
      if (!answer || !('vectors' in answer)) {
        vector.tileFailed(key);

        return;
      }
      if (!(await uploadTile(key, tile, answer.vectors))) return;
      if (style !== state.style) await restyleTile(await state.renderer, key, tile);
    } finally {
      if (inFlight.get(key) === controller) inFlight.delete(key);
    }
  };

  /** Uploads tile `key` as the workers cut it: whether the engine took it. The engine refusing it (a buffer past the
   * GPU's limits) is reported, the tile asked for again later */
  const uploadTile = async (key: number, tile: TileTriple, vectors: TileVectors): Promise<boolean> => {
    try {
      return await vector.setTile(key, tile, { ...vectors, places: placed(vectors.patterns) });
    } catch (error) {
      console.warn('isard: a vector tile not drawn', error);
      vector.tileFailed(key);

      return false;
    }
  };

  /** The values evaluated at the camera's zoom (`sublayers`: caps, joins, translations, dashes) sent again as the zoom
   * moves by `ZOOM_STEP`, and where the camera stops, when the style has some that follow it: `send` with the style
   * layers */
  const followZoom = (send: (list: StyleLayer[]) => void) => {
    let sentAt = Number.NaN;
    const sendAt = (zoom: number) => {
      state.renderer
        .then(({ layers: list }) => {
          const current = state.own ?? list;

          if (context.destroyed() || !current.some(followsZoom)) return;
          sentAt = zoom;
          send(current);
        })
        .catch(() => undefined);
    };
    const offMove = map.on('move', () => {
      const zoom = map.getCamera().zoom;

      // A zoom curve barely moves within a tenth of a level
      if (Math.abs(zoom - sentAt) >= ZOOM_STEP) sendAt(zoom);
    });
    const offEnd = map.on('moveend', () => {
      const zoom = map.getCamera().zoom;

      if (zoom !== sentAt) sendAt(zoom);
    });

    context.stopWith(vector, () => {
      offMove();
      offEnd();
    });
  };

  /** What the engine's streaming asks of the page for the layer's tiles, after each frame */
  const loader: VectorTileLoader = {
    load: (key, z, x, y, urgent) => {
      // A style that failed is reported by `ready`, the tile told failed
      loadTile(key, [z, x, y], urgent).catch(() => undefined);
    },
    cancel: (key) => {
      inFlight.get(key)?.abort();
      inFlight.delete(key);
      vector.cancelTile(key);
    },
    unload: (key) => {
      vector.forgetTile(key);
    },
  };

  /** Aborts every tile in flight */
  const abortAll = () => {
    inFlight.forEach((controller) => {
      controller.abort();
    });
    inFlight.clear();
  };

  /** The style layers changed: the workers' copy, then the styles of the tiles drawn (those kept out of view let go) */
  const restyle = async (list: StyleLayer[]) => {
    state.own = list;
    state.style++;
    state.renderer = state.renderer.then(({ key }) => context.renderer(() => false, cut(list), key));
    vector.forgetKeptTiles();

    const renderer = await state.renderer;

    vector.setSublayers(sublayers(list));
    drape(list);
    await Promise.all(vector.drawnTiles().map(([key, { tile }]) => restyleTile(renderer, key, tile)));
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
          vector.recutTiles();

          return undefined;
        }

        return restyle(next);
      })
      .catch(() => undefined);
  };
  /** The quality or the relief changed: the fills and lines draped or not, the tiles as far as the quality reaches */
  vector.refresh = () => {
    state.renderer
      .then(({ maxzoom, layers: list }) => {
        if (context.destroyed()) return;
        drape(state.own ?? list);
        vector.setLoading({
          firstLevel: 0,
          deepest: deepestLevel(maxzoom),
          reach: map.quality.reach,
          loader,
          abortAll,
        });
      })
      .catch(() => undefined);
  };
  vector.styled = state.renderer.then(({ layers: list }) => {
    if (!context.destroyed()) vector.setSublayers(sublayers(state.own ?? list));
  });
  // Reported by the style's `ready`
  vector.styled.catch(() => undefined);
  // The engine streams the tiles once the style is known (its source's deepest level)
  vector.refresh();
  followZoom((list) => {
    vector.setSublayers(sublayers(list));
  });

  context.stopWith(vector, abortAll);

  return vector;
};
