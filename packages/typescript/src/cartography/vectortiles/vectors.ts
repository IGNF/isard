/**
 * The vector layer of a vector basemap (`VectorTiles.vectors`): its fills, lines and buildings cut by the workers
 * into geometry the engine draws, and how its style layers are read for the engine. The engine chooses the tiles of
 * the view at each frame (its streaming) and starts their tasks itself (`isard_system::ports::tasks`), its style
 * broadcast to the workers once and restyling its tiles as the application changes it
 * (`isard_layers::vector_tiles::layer`): this layer is the page's side of those tasks (`host`), which runs each on the
 * worker of its source tile and hands its result to the engine.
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
import type { VectorLayer } from '../vectors.ts';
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

/** A tile's level, column and row */
type Tile = [z: number, x: number, y: number];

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

  /**
   * Over the relief at the medium and low qualities, its fills and lines drawn into raster tiles draped on the ground
   * (`raster`, the style layers as `list` has them) in place of their geometry: some a sixth of their GPU time over
   * the Alps tilted (13.6 ms a frame as geometry, 1.7 draped), for the draped tiles' pool (82 MB at 512 pixels, 49 at
   * the low quality's 256); made again as the list, the quality or the relief change
   */
  const draping: { list?: readonly StyleLayer[]; size?: number | undefined; raster?: RasterLayer | undefined } = {};
  const drape = (list: readonly StyleLayer[]) => {
    const quality = map.getQuality();
    const size = map.hasRelief && quality !== 'high' ? DRAPED_TILES[quality] : undefined;

    if (draping.list === list && draping.size === size) return;
    draping.list = list;
    draping.size = size;

    const flat = list.filter((l) => DRAPED_TYPES.has(l.type));

    // The one before out of the tiles' layers too (the layer removes it)
    if (draping.raster) context.layers.splice(context.layers.indexOf(draping.raster), 1);
    draping.raster = size && flat.length ? context.drape(flat, size) : undefined;
    // Draped or no longer: the engine cuts the tiles again, with their fills and lines or without
    vector.setDraped(draping.raster);
  };

  /** The layer's key in the workers, under which its style is broadcast */
  const key = context.taskKey();

  /** Where 3D buildings stand over source tile `source` (none known: the style's buildings kept) */
  const coveredOver = async ([z, x, y]: Tile) => {
    const n = 2 ** z;
    const covered = await coverage
      ?.within([longitude(x / n), latitude((y + 1) / n), longitude((x + 1) / n), latitude(y / n)])
      .catch(() => undefined);

    return covered?.length ? { covered } : {};
  };

  /** The tasks the engine started, by id, each aborted if the engine cancels it */
  const inFlight = new Map<number, AbortController>();

  /** Task `id` of tile `tile` run on the worker of its source tile, its result handed to the engine; a failure told to
   * the engine, which asks for the tile again after a pause */
  const run = async (id: number, input: Uint8Array, source: Tile, urgent: boolean) => {
    const controller = new AbortController();

    inFlight.set(id, controller);
    try {
      await sprites;

      const [z, x, y] = source;
      const covered = await coveredOver(source);
      const work: BasemapWork = {
        type: 'vectors',
        key,
        input,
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
      vector.setTile(id, answer.vectors, placed(answer.vectors.patterns));
    } finally {
      if (inFlight.get(id) === controller) inFlight.delete(id);
    }
  };

  /** Aborts task `id` if it is in flight */
  const abort = (id: number) => {
    inFlight.get(id)?.abort();
    inFlight.delete(id);
  };

  /** The page's side of the layer's tasks, which the engine starts after each frame */
  const host: VectorTileTaskHost = {
    broadcast: (version, style) => {
      context.broadcast({ type: 'vectorStyle', key, version, style });
    },
    start: (id, input, [, , , sz = 0, sx = 0, sy = 0], urgent) => {
      // A task of the same id replaces the one in flight (a tile restyled again); the input is a view of the engine's
      // memory: copied
      abort(id);
      run(id, input.slice(), [sz, sx, sy], urgent).catch(() => undefined);
    },
    cancel: abort,
    forget: abort,
  };

  /** Aborts every task in flight */
  const abortAll = () => {
    inFlight.forEach((controller) => {
      controller.abort();
    });
    inFlight.clear();
  };

  // A style layer changed: its fills and lines draped again, if they are
  vector.restyled = () => {
    if (draping.size !== undefined) drape(vector.layers);
  };
  /** The quality or the relief changed: the fills and lines draped or not, the tiles as far as the quality reaches */
  vector.refresh = () => {
    base
      .then(({ maxzoom }) => {
        if (context.destroyed()) return;
        drape(vector.layers);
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
  vector.styled = base.then(({ layers: list, tiles, maxzoom }) => {
    if (context.destroyed()) return;
    // Their lines glowing at night by `streets`, else the engine's streets
    const lit = streets ? Uint8Array.from(list, (l) => (streets(l) ? 1 : 0)) : new Uint8Array();

    vector.setVectorStyle({ layers: list, lit, tiles, maxzoom, roofs });
  });
  // Reported by the style's `ready`
  vector.styled.catch(() => undefined);
  // The engine streams the tiles once the style is known (its source's deepest level)
  vector.refresh();

  context.stopWith(vector, abortAll);

  return vector;
};
