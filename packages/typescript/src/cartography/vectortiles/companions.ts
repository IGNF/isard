/**
 * The companions of the vector layer of a vector basemap (`VectorTiles.vectors`): its fills, lines and buildings cut by
 * the workers into geometry the engine draws. The engine chooses the tiles of
 * the view at each frame (its streaming) and starts their tasks itself (`isard_system::ports::tasks`), its style
 * broadcast to the workers once and restyling its tiles as the application changes it
 * (`isard_layers::vector_tiles::layer`): this layer is the page's side of those tasks (`host`), which runs each on the
 * worker of its source tile and hands its result to the engine.
 */

import type { Tiles3dLayer } from '../../city/tiles3d.api.ts';
import type { BasemapWork } from '../../decoding/basemap/protocol.ts';
import { loadedEngine } from '../../engine-loader.ts';
import { type StyleLayer, vectorKind } from '../../style/vectorstyle.ts';
import type { Drape, Quality } from '../../types.ts';
import { latitude, longitude } from '../../util/geo.ts';
import type { VectorTileTaskHost } from '../../wasm/isard_webgpu.js';
import type { Icons } from '../icons.ts';
import type { RasterLayer } from '../raster.api.ts';
import { VectorLayerCompanionsApi, type VectorsOptions } from '../vectors.api.ts';
import type { VectorLayerBase } from '../vectors.ts';
import type { VectorTilesContext } from './context.ts';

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

  return places;
};

/** Where a tile's labels' icons (`names`) are in the icon atlas, as the engine's `vectorTileArrived` takes them: x, y
 * each, -1, -1 for an image the atlas does not have */
const iconPlaces = (names: readonly string[] | undefined, icons: Icons, prefix: string): Int32Array =>
  Int32Array.from(
    (names ?? []).flatMap((name) => {
      const icon = icons.get(prefix + name);

      return icon ? [icon.x, icon.y] : [-1, -1];
    }),
  );

/** A tile's level, column and row */
type Tile = [z: number, x: number, y: number];

/** The paint properties of the patterns `vectors()` draws, whose images come from the style's sprite */
const PATTERNS = ['fill-pattern', 'background-pattern', 'line-pattern', 'fill-extrusion-pattern'];

/**
 * What a vector layer's `VectorTiles` does for it (`VectorLayerCompanionsApi`, declared in Rust): the raster layer its
 * fills and lines are draped by over the relief at the medium and low qualities, its 3D buildings, its patterns'
 * places in the icon atlas, the page's side of its tiles' tasks (each run on the worker of its source tile, its result
 * handed to the engine). Each goes to its slice (draping, 3D Tiles, labels).
 */
export class VectorLayerCompanions extends VectorLayerCompanionsApi {
  private readonly context: VectorTilesContext;
  private readonly vector: VectorLayerBase;
  /** The 3D buildings over the layer's ground (`buildings3d`) */
  private readonly buildings: Tiles3dLayer | undefined;
  /** The style layers drawn, and the source they are cut from */
  private readonly base: Promise<{ tiles: string; maxzoom: number; layers: StyleLayer[] }>;
  /** The style's sprites among the map's icons, if a layer drawn has a pattern: waited for before the first tiles */
  private readonly sprites: Promise<void>;
  /** Resolved once the style is loaded and sent to the engine */
  private readonly loaded: Promise<void>;
  /** The layer's key in the workers, under which its style is broadcast */
  private readonly key: string;
  /** The tasks the engine started, by id, each aborted if the engine cancels it */
  private readonly inFlight = new Map<number, AbortController>();
  /**
   * Over the relief at the medium and low qualities, its fills and lines drawn into raster tiles draped on the ground
   * (`raster`, the style layers as `list` has them) in place of their geometry: some a sixth of their GPU time over
   * the Alps tilted (13.6 ms a frame as geometry, 1.7 draped), for the draped tiles' pool (82 MB at 512 pixels, 49 at
   * the low quality's 256); made again as the list, the quality or the relief change
   */
  private readonly draping: {
    list?: readonly StyleLayer[];
    size?: number | undefined;
    raster?: RasterLayer | undefined;
  } = {};
  /** The page's side of the layer's tasks, which the engine starts after each frame */
  private readonly tasks: VectorTileTaskHost = {
    broadcast: (version, style) => {
      // `style` is a view of the engine's memory: posted as is, the whole memory would be copied to each worker
      this.context.broadcast({ type: 'vectorStyle', key: this.key, version, style: style.slice() });
    },
    start: (id, input, [, , , sz = 0, sx = 0, sy = 0], urgent) => {
      // A task of the same id replaces the one in flight (a tile restyled again); the input is a view of the engine's
      // memory: copied
      this.abort(id);
      this.run(id, input.slice(), [sz, sx, sy], urgent).catch(() => undefined);
    },
    cancel: (id) => this.abort(id),
    forget: (id) => this.abort(id),
  };

  constructor(context: VectorTilesContext, vector: VectorLayerBase, options: VectorsOptions) {
    super();

    const { layers = () => true, extraLayers = [], streets, roofs = 'data' } = options;

    this.context = context;
    this.vector = vector;
    this.key = context.taskKey();
    this.buildings =
      options.buildings3d &&
      context.map.addTiles3d({ ...options.buildings3d, ...(options.before && { before: options.before }) });
    if (this.buildings) {
      vector.companions.push(this.buildings);
      this.buildings.setFacades(options.facades ?? false);
      if (options.drape) this.buildings.setDrape(options.drape);
    }
    this.base = context.ready.then(({ style, tiles, maxzoom }) => ({
      tiles,
      maxzoom,
      // The style's layers kept, then the application's own of the same source
      layers: [...style.layers.filter(layers), ...extraLayers].filter((l) => vectorKind(l) !== undefined),
    }));
    // Reported by the style's `ready`
    this.base.catch(() => undefined);
    this.sprites = context.ready
      .then(({ style }) =>
        [...style.layers.filter(layers), ...extraLayers].some((l) => PATTERNS.some((k) => l.paint?.[k] !== undefined))
          ? context.addSprites()
          : undefined,
      )
      .catch(() => undefined);
    this.loaded = this.base.then(({ layers: list, tiles, maxzoom }) => {
      if (context.destroyed()) return;
      // Their lines glowing at night by `streets`, else the engine's streets
      const lit = streets ? Uint8Array.from(list, (l) => (streets(l) ? 1 : 0)) : new Uint8Array();

      vector.setVectorStyle({ layers: list, lit, tiles, maxzoom, roofs });
    });
    // Reported by the style's `ready`
    this.loaded.catch(() => undefined);
    context.layers.push(vector);
    // The engine streams the tiles once the style is known (its source's deepest level)
    this.refresh();
    context.stopWith(vector, () => this.abortAll());
  }

  styled(): Promise<void> {
    return this.loaded;
  }

  restyled(): void {
    if (this.draping.size !== undefined) this.drape(this.vector.getStyle().layers);
  }

  refresh(): void {
    this.base
      .then(({ maxzoom }) => {
        if (this.context.destroyed()) return;
        this.drape(this.vector.getStyle().layers);
        this.vector.setLoading({
          firstLevel: 0,
          maxzoom,
          reach: this.context.map.quality.reach,
          tasks: this.tasks,
          abortAll: () => this.abortAll(),
        });
      })
      .catch(() => undefined);
  }

  buildings3d(): Tiles3dLayer | undefined {
    return this.buildings;
  }

  setFacades(facades: boolean): void {
    this.buildings?.setFacades(facades);
  }

  setDrape(drape?: Drape): void {
    this.buildings?.setDrape(drape);
  }

  /** The style layers `list` draped as the quality and the relief ask, or drawn as geometry again */
  private drape(list: readonly StyleLayer[]): void {
    const { map } = this.context;
    const quality = map.getQuality();
    const size = map.hasRelief && quality !== 'high' ? DRAPED_TILES[quality] : undefined;

    if (this.draping.list === list && this.draping.size === size) return;
    this.draping.list = list;
    this.draping.size = size;

    const flat = list.filter((l) => DRAPED_TYPES.has(l.type));

    // The one before out of the tiles' layers too (the layer removes it)
    if (this.draping.raster) this.context.layers.splice(this.context.layers.indexOf(this.draping.raster), 1);
    this.draping.raster = size && flat.length ? this.context.drape(flat, size) : undefined;
    // Draped or no longer: the engine cuts the tiles again, with their fills and lines or without
    this.vector.setDraped(this.draping.raster);
  }

  /** Where 3D buildings stand over source tile `source` (none known: the style's buildings kept) */
  private async coveredOver([z, x, y]: Tile): Promise<{ covered?: number[] }> {
    const n = 2 ** z;
    const covered = await this.buildings
      ?.coverage([longitude(x / n), latitude((y + 1) / n), longitude((x + 1) / n), latitude(y / n)])
      .catch(() => undefined);

    return covered?.length ? { covered } : {};
  }

  /** Task `id` of tile `tile` run on the worker of its source tile, its result handed to the engine; a failure told to
   * the engine, which asks for the tile again after a pause */
  private async run(id: number, input: Uint8Array, source: Tile, urgent: boolean): Promise<void> {
    const controller = new AbortController();

    this.inFlight.set(id, controller);
    try {
      await this.sprites;

      const [z, x, y] = source;
      const covered = await this.coveredOver(source);
      const work: BasemapWork = {
        type: 'vectors',
        key: this.key,
        input,
        priority: urgent ? 'high' : 'auto',
        ...covered,
      };
      // The worker reports its own failures (a download, a trap of its module)
      const answer = await this.context.request(z, x, y, work, controller.signal).catch(() => undefined);

      if (controller.signal.aborted) return;
      if (!answer || !('vectors' in answer)) {
        this.vector.tileFailed(id);

        return;
      }
      const { icons } = this.context.map;

      this.vector.setTile(
        id,
        answer.vectors,
        patternPlaces(answer.vectors.patterns, icons, this.context.iconPrefix),
        iconPlaces(answer.vectors.icons, icons, this.context.iconPrefix),
      );
    } finally {
      if (this.inFlight.get(id) === controller) this.inFlight.delete(id);
    }
  }

  /** Aborts task `id` if it is in flight */
  private abort(id: number): void {
    this.inFlight.get(id)?.abort();
    this.inFlight.delete(id);
  }

  /** Aborts every task in flight */
  private abortAll(): void {
    this.inFlight.forEach((controller) => {
      controller.abort();
    });
    this.inFlight.clear();
  }
}
