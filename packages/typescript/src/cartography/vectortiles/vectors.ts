/**
 * The vector layer of a vector basemap (`VectorTiles.vectors`): its fills, lines and buildings cut by the workers
 * into geometry the engine draws, and how its style layers are read for the engine. The engine chooses the tiles of
 * the view at each frame (its streaming) and starts their tasks itself (`isard_system::ports::tasks`), its style
 * broadcast to the workers once: this layer is the page's side of those tasks (`host`), which runs each on the worker
 * of its source tile and hands its result to the engine.
 */

import type { RoofMode } from '../../city/roofs.ts';
import { tilesetCoverage } from '../../city/tileset.ts';
import type { BasemapWork } from '../../decoding/basemap/protocol.ts';
import { loadedEngine } from '../../engine-loader.ts';
import { type StyleLayer, vectorKind } from '../../style/vectorstyle.ts';
import type { Drape, Placement, Quality, Tiles3dOptions } from '../../types.ts';
import { latitude, longitude } from '../../util/geo.ts';
import type { VectorTileTaskHost } from '../../wasm/isard_webgpu.js';
import type { Icons } from '../icons.ts';
import type { RasterLayer } from '../raster.ts';
import type { Tile, VectorLayer } from '../vectors.ts';
import type { VectorTilesContext } from './context.ts';

/** The deepest level `vectors()` cuts its tiles at: past the source's deepest level, its tiles cut again into deeper
 * ones (overzoom, as MapLibre does) down to level 18, their styles those of their level, smaller tiles
 * drawn in a closer view; past it, the tiles of that level stretched */
const OVERZOOM_LEVEL = 18;

/** The deepest level of the tiles of `vectors()` over a source whose deepest is `maxzoom` */
const deepestLevel = (maxzoom: number): number => Math.max(maxzoom, OVERZOOM_LEVEL);

/** The pixels of the tiles a vector style's fills and lines are draped by over the relief, per quality (`vectors`): the
 * low quality's a quarter of the texels, its pool 33 MB lighter */
const DRAPED_TILES: Record<Exclude<Quality, 'high'>, number> = { medium: 512, low: 256 };
/** The style layers draped (its fills, lines, background), the others (blocks, circles) drawn as geometry */
const DRAPED_TYPES: ReadonlySet<string> = new Set(['fill', 'line', 'background']);

/** Whether a style layer draws streets, which glow at night: its id names a road (OpenMapTiles' styles, PLAN IGN's),
 * not its casing, a railway, a path or a tunnel. Said by the engine (`isard_layers::vector_tiles::rules::is_street`):
 * a map has loaded it */
export const isStreet = (layer: StyleLayer): boolean => loadedEngine().isStreet(layer.id);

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

/** The options of `VectorTiles.vectors` */
export interface VectorsOptions extends Placement {
  layers?: (layer: StyleLayer) => boolean;
  /** The line layers whose lines glow at night (default: the streets, `isStreet`, said by the engine) */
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
  const { layers = () => true, streets, before, roofs = 'data', facades = false } = options;
  const vector = map.addVectorLayer(before);
  // The 3D buildings over the layer's ground, and where they stand
  const buildings = options.buildings3d && map.addTiles3d({ ...options.buildings3d, ...(before && { before }) });
  const coverage = options.buildings3d && tilesetCoverage(options.buildings3d.url);

  if (buildings) vector.companions.push(buildings);
  vector.buildings3d = buildings;
  vector.setFacades(facades);
  if (options.drape) vector.setDrape(options.drape);
  /** The style layers drawn, and the source they are cut from */
  const base = context.ready.then(({ style, tiles, maxzoom }) => ({
    tiles,
    maxzoom,
    layers: style.layers.filter((l) => vectorKind(l) !== undefined && layers(l)),
  }));
  const state: {
    /** The style layers as the application changed them (`setPaintProperty`…): a copy, its style left as it is */
    own?: StyleLayer[];
    /** Bumped by each restyle: a tile cut under an older style is restyled once it is there */
    style: number;
  } = { style: 0 };

  // Reported by the style's `ready`
  base.catch(() => undefined);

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

  /** The style layers drawn to the engine, which follows their values of the zoom at each frame; their lines glowing
   * at night by `streets`, else the engine's streets */
  const setStyleLayers = (list: StyleLayer[]) => {
    vector.setStyleLayers(list, streets ? Uint8Array.from(list, (l) => (streets(l) ? 1 : 0)) : new Uint8Array());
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
    sendStyle(list);
    vector.recutTiles();

    return true;
  };
  /** The style layers the workers cut the tiles under: draped, the fills' and lines' features left out (their
   * sublayers kept, numbered as the style's) */
  const cut = (list: StyleLayer[]): StyleLayer[] =>
    draping.raster ? list.map((l) => (l.type === 'fill' || l.type === 'line' ? { ...l, filter: false } : l)) : list;

  /** The style the workers cut the tiles under, broadcast to them by the engine (its version named by each task) */
  const sendStyle = (list: StyleLayer[]) => {
    base
      .then(({ tiles, maxzoom }) => {
        vector.setTaskStyle({ layers: cut(list), tiles, maxzoom, roofs });
      })
      .catch(() => undefined);
  };
  /** The layer's key in the workers, under which its style is broadcast */
  const key = context.taskKey();

  /** Where 3D buildings stand over source tile `source` (none known: the style's buildings kept) */
  const coveredOver = async ([z, x, y]: Tile['source']) => {
    const n = 2 ** z;
    const covered = await coverage
      ?.within([longitude(x / n), latitude((y + 1) / n), longitude((x + 1) / n), latitude(y / n)])
      .catch(() => undefined);

    return covered?.length ? { covered } : {};
  };

  /** The style version each tile was cut or last restyled under: a tile arriving during a restyle is seen by both the
   * restyle and its own task, and restyled once */
  const styledUnder = new Map<number, number>();

  /** Asks the workers again for the styles of tile `id` under the current style; the tile's geometry stays */
  const restyleTile = async (id: number, tile: Tile) => {
    if (styledUnder.get(id) === state.style) return;
    styledUnder.set(id, state.style);

    const [z, x, y] = tile.source;
    const work: BasemapWork = {
      type: 'vectors',
      key,
      input: tile.input,
      styles: true,
      ...(await coveredOver(tile.source)),
    };
    const r = await context.request(z, x, y, work).catch(() => undefined);

    if (r && 'styles' in r) vector.setTileStyles(id, tile.input, r.styles, placed(r.patterns));
  };

  /** The tasks the engine started, by id, each aborted if the engine cancels it */
  const inFlight = new Map<number, AbortController>();

  /** Task `id` of tile `tile` run on the worker of its source tile, its result handed to the engine; a failure told to
   * the engine, which asks for the tile again after a pause */
  const run = async (id: number, tile: Tile, urgent: boolean) => {
    const controller = new AbortController();
    // A tile cut under a style changed meanwhile is restyled once it is there
    const style = state.style;

    inFlight.set(id, controller);
    try {
      await sprites;

      const [z, x, y] = tile.source;
      const covered = await coveredOver(tile.source);
      const work: BasemapWork = {
        type: 'vectors',
        key,
        input: tile.input,
        priority: urgent ? 'high' : 'auto',
        ...covered,
      };
      // The worker reports its own failures (a download, a trap of its module)
      const answer = await context.request(z, x, y, work, controller.signal).catch(() => undefined);

      if (controller.signal.aborted) return;
      if (!answer || !('vectors' in answer)) {
        vector.tileFailed(id);

        return;
      }
      if (!vector.setTile(id, tile, answer.vectors, placed(answer.vectors.patterns))) return;
      styledUnder.set(id, style);
      if (style !== state.style) await restyleTile(id, tile);
    } finally {
      if (inFlight.get(id) === controller) inFlight.delete(id);
    }
  };

  /** The page's side of the layer's tasks, which the engine starts after each frame */
  const host: VectorTileTaskHost = {
    broadcast: (version, style) => {
      context.broadcast({ type: 'vectorStyle', key, version, style });
    },
    start: (id, input, [z = 0, x = 0, y = 0, sz = 0, sx = 0, sy = 0], urgent) => {
      // The input is a view of the engine's memory: copied, kept for a restyle
      run(id, { tile: [z, x, y], source: [sz, sx, sy], input: input.slice() }, urgent).catch(() => undefined);
    },
    cancel: (id) => {
      inFlight.get(id)?.abort();
      inFlight.delete(id);
    },
    forget: (id) => {
      styledUnder.delete(id);
      vector.forgetTile(id);
    },
  };

  /** Aborts every task in flight */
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
    sendStyle(list);
    await base;
    vector.forgetKeptTiles();

    // The tiles there now; one arriving from here on was cut under the former style and restyles itself (`run`)
    const drawn = vector.drawnTiles();

    setStyleLayers(list);
    drape(list);
    await Promise.all(drawn.map(([id, tile]) => restyleTile(id, tile)));
  };

  vector.restyle = (id, group, name, value) => {
    base
      .then(({ layers: list }) => {
        const next = (state.own ?? list).map((l) =>
          l.id === id ? { ...l, [group]: { ...l[group], [name]: value } } : l,
        );

        // Visibility and dashes are the engine's: the tiles stay as they are
        if ((group === 'layout' && name === 'visibility') || name === 'line-dasharray') {
          state.own = next;
          setStyleLayers(next);
          drape(next);

          return undefined;
        }
        // An outline added or taken away: a feature more or less in each tile, cut again
        if (name === 'fill-outline-color' || name === 'fill-antialias') {
          state.own = next;
          state.style++;
          sendStyle(next);
          setStyleLayers(next);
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
    base
      .then(({ maxzoom, layers: list }) => {
        if (context.destroyed()) return;
        drape(state.own ?? list);
        vector.setLoading({
          firstLevel: 0,
          deepest: deepestLevel(maxzoom),
          reach: map.quality.reach,
          tasks: host,
          abortAll,
        });
      })
      .catch(() => undefined);
  };
  vector.styled = base.then(({ layers: list }) => {
    if (context.destroyed()) return;
    setStyleLayers(state.own ?? list);
    sendStyle(state.own ?? list);
  });
  // Reported by the style's `ready`
  vector.styled.catch(() => undefined);
  // The engine streams the tiles once the style is known (its source's deepest level)
  vector.refresh();

  context.stopWith(vector, abortAll);

  return vector;
};
