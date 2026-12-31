/**
 * The vector layer's hand-written base (`VectorLayer`, generated in `generated/cartography/vectors.ts` from its
 * declaration in `isard_layers::vector_tiles::api`): the fills and lines of a MapLibre style drawn as geometry, tile by
 * tile (`VectorTiles.vectors`). The workers cut each vector tile into polygons and lines and style its features; the
 * engine draws the style's layers in their order, each over its zoom range.
 *
 * Two classes: `VectorLayerBase`, the layer the application holds, which keeps what the engine was told of it (told
 * again to an engine made anew); and its `VectorLayerCompanions`, below, which gives it its style once loaded and is the
 * page's side of its tiles' tasks. The engine chooses the tiles of the view at each frame (its streaming) and starts
 * their tasks itself (`isard_system::ports::tasks`, tasks named `vectors`); `VectorLayerCompanions.run` runs each on the
 * worker of its source tile and hands its result to the engine (`vectorTileArrived`), which uploads it on a coming frame.
 */

import type { Feature } from '../data/features.ts';
import type { TileVectors } from '../decoding/tasks.ts';
import { loadedEngine } from '../engine-loader.ts';
import type { RasterLayer } from '../generated/cartography/raster.ts';
import type { VectorLayerCompanionsApi, VectorsOptions } from '../generated/cartography/vectors.ts';
import type { Tiles3dLayer } from '../generated/city/tiles3d.ts';
import type { RoofMode } from '../generated/types.ts';
import type { Engine, TaskHost } from '../generated/wasm/isard_webgpu.js';
import { Layer } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';
import { type Json, keptLayers, type StyleLayer } from '../style/style.ts';
import { warnOfUnsupported } from '../style/unsupported.ts';
import type { Drape } from '../types.ts';
import { latitude, longitude } from '../util/geo.ts';
import { report } from '../util/report.ts';
import { InFlight } from './vectortiles/in-flight.ts';
import type { EngineStyle, LoadedStyle, VectorTiles, VectorTilesContext } from './vectortiles.ts';

/** The properties of a picked feature, with the style layer that drew it */
export type VectorFeature = Feature<Record<string, unknown>> & { layer: string; sourceLayer: string | undefined };

/** A layer's style, as its `VectorTiles` loaded it (`setVectorStyle`) */
export interface VectorLayerStyleInput {
  /** The style layers drawn, in order (the tiles' sublayers) */
  layers: readonly StyleLayer[];
  /** Per style layer, whether its lines glow at night (the `streets` option); empty: the streets (`isStreet`) */
  lit: Uint8Array;
  /** The source's tile URL (`{z}`, `{x}`, `{y}`) */
  tiles: string;
  /** The source's deepest level */
  maxzoom: number;
  roofs: RoofMode;
}

/** A vector layer's style as the application changed it (`getStyle`) */
export interface VectorLayerStyle {
  /** The style layers drawn, in order, their properties and their filter as set (`setPaintProperty`,
   * `setLayoutProperty`, `setFilter`) */
  readonly layers: readonly StyleLayer[];
}

/** How the engine streams the layer's tiles (`setVectorTileLoading`): the source's deepest level `maxzoom` (the engine
 * cuts its tiles further, down to its overzoom level), how far toward the horizon (the quality's reach), where its
 * tasks run (the page's side of its `Tasks`: the workers), and what aborts every task in flight (an engine made anew
 * numbers its tiles anew: an answer for a former number would be taken for another tile) */
export interface VectorTileLoading {
  maxzoom: number;
  reach: number;
  tasks: TaskHost;
  abortAll: () => void;
}

/**
 * The hand-written part of `VectorLayer` (`generated/cartography/vectors.ts`, generated from its Rust declaration): its
 * id in the engine, its style as loaded and how its tiles stream, its visibility, what it reads back (its style as
 * changed, its tiles drawn, a picked feature). Its companions (`VectorLayerCompanions`) come from its `VectorTiles`.
 */
export abstract class VectorLayerBase extends Layer {
  /** @internal Its tiles stream as far as the view goes, whatever the quality's reach: the mask of a raster layer, which
   * would show whole, or not at all, past it */
  wholeView = false;

  /** @internal What its `VectorTiles` does for it: its tasks, its 3D buildings, its sprites (`VectorLayerCompanions`,
   * below) */
  protected readonly host: VectorLayerCompanionsApi;
  /** How the engine streams its tiles, sent again to an engine made anew */
  private loading: VectorTileLoading | undefined;
  /** Its style as loaded, sent again to an engine made anew */
  private style: VectorLayerStyleInput | undefined;
  /** Its tiles' labels and the symbol layer that shows them (`setLabels`), sent again to an engine made anew */
  private labels: { style: string; symbols: Layer; spritePrefix: string } | undefined;
  /** @internal A `VectorTiles.labels` is about to give it its labels (`setLabels`), once their style and sprites are
   * loaded: its tiles do not wait for them (their fills and lines drawn at once, a labels task of each tile then brings
   * its labels), no other labels take it for their tiles meanwhile */
  labelsComing = false;
  /** Its style as changed (`getStyle`), made again after a change */
  private changedStyle: VectorLayerStyle | undefined;
  /** The whole layer shown (`setVisible`), over each style layer's visibility */
  private shown = true;
  /** @internal Called as the layer is shown or hidden (`setVisible`): the raster layers of its style follow it */
  readonly whenShown: (() => void)[] = [];
  /** The style layers raising buildings (`fill-extrusion`), of those drawn */
  private extrusions: readonly StyleLayer[] = [];
  private raising = false;
  /** @internal Called as the layer starts or stops raising buildings (`raisesBuildings`): the labels go up on the roofs
   * or down to the ground */
  readonly whenRaised: (() => void)[] = [];
  /** Whether the picking answers its features (`setPickable`) */
  private pickable = true;
  /** How many of its first style layers are drawn under the raster layers it is over (`setUnder`) */
  private under = 0;

  constructor(map: GeoMap, tiles: VectorTiles, options: VectorsOptions) {
    super(map);
    this.host = tiles.vectorCompanions(this, options);
  }

  protected abstract applySettings(engine: Engine, id: number): void;
  protected abstract applyProperties(engine: Engine, id: number): void;
  protected abstract propertiesSet(layer: string): {
    paint: Record<string, Json>;
    layout: Record<string, Json>;
    filter: Json | undefined;
  };

  /** @internal Resolved once the style is loaded and sent to the engine */
  get styled(): Promise<void> {
    return this.host.styled();
  }

  /** Resolves once the style is loaded, its layers drawn known (`getStyle`), and the map has drawn the layer;
   * rejected if the style fails */
  override get ready(): Promise<void> {
    return this.styled.then(() => super.ready);
  }

  /** @internal Its tiles as far as the map's quality reaches */
  override qualityChanged(): void {
    this.host.refresh();
  }

  /** Its style as the application changed it: the style layers drawn, in order, with the properties set
   * (`setPaintProperty`, `setLayoutProperty`; a property set to `null` back to its default) and the filters
   * (`setFilter`); no layers before the style is loaded (`ready`) */
  getStyle(): VectorLayerStyle {
    if (this.changedStyle) return this.changedStyle;

    const merged = (base: Record<string, Json> | undefined, set: Record<string, Json>) =>
      Object.fromEntries(Object.entries({ ...base, ...set }).filter(([, value]) => value !== null));
    const layers = (this.style?.layers ?? []).map((layer): StyleLayer => {
      const set = this.propertiesSet(layer.id);
      const { filter: styleFilter, ...unfiltered } = layer;
      // A filter set to `null` is none, not the style's
      const filter = set.filter === undefined ? styleFilter : set.filter;
      const changed = {
        ...unfiltered,
        paint: merged(layer.paint, set.paint),
        layout: merged(layer.layout, set.layout),
      };

      return filter === undefined || filter === null ? changed : { ...changed, filter };
    });

    this.changedStyle = { layers };

    return this.changedStyle;
  }

  /** The 3D buildings drawn in place of its raised ones (`vectors({ buildings3d })`), to pick them
   * (`map.pickFeature`); undefined without */
  getBuildings3d(): Tiles3dLayer | undefined {
    return this.host.buildings3d();
  }

  /** Keys of the tiles drawn (`z/x/y`) */
  getTileKeys(): string[] {
    if (this.id < 0) return [];

    const keys = this.map.engine.vectorTileKeys(this.id);

    return Array.from({ length: keys.length / 3 }, (_, i) => `${keys[3 * i]}/${keys[3 * i + 1]}/${keys[3 * i + 2]}`);
  }

  /** @internal A property was set: the style as changed made again when asked */
  protected propertiesChanged(): void {
    this.changedStyle = undefined;
    this.followBuildings();
  }

  /** @internal Whether it shows raised buildings: the layer shown, and one of its `fill-extrusion` style layers too */
  get raisesBuildings(): boolean {
    return this.raising;
  }

  /** Works out whether it raises buildings after a change, and tells it when it differs. Only the few `fill-extrusion`
   * layers are read: a paint property may be set at each frame */
  private followBuildings(): void {
    const raising =
      this.shown &&
      this.extrusions.some(({ id, layout }) => {
        const { visibility } = { ...layout, ...this.propertiesSet(id).layout };

        return visibility !== 'none';
      });

    if (raising === this.raising) return;
    this.raising = raising;
    this.whenRaised.forEach((follow) => {
      follow();
    });
  }

  /** @internal An error if the style, loaded, has no style layer `layer` drawn */
  protected checkStyleLayer(layer: string): void {
    if (this.style && !this.style.layers.some((l) => l.id === layer))
      throw new Error(`isard: no style layer "${layer}" drawn by the vector layer`);
  }

  /** @internal Whether the engine has its style: a property set is sent to it now, else after the style */
  protected styleSent(): boolean {
    return this.id >= 0 && this.style !== undefined;
  }

  /** @internal Whether the style draws style layer `layer`; reported if not (its properties set, not sent) */
  protected drawsStyleLayer(layer: string): boolean {
    if (this.style?.layers.some((l) => l.id === layer)) return true;
    console.warn(`isard: no style layer "${layer}" in the vector layer's style: its properties not set`);

    return false;
  }

  /** @internal Property `name` of `group` of style layer `layer`: as set (`set`), else as the style has it; undefined:
   * its default (a property set to `null` too) */
  protected propertyOf(
    set: Record<string, Json> | undefined,
    group: 'paint' | 'layout',
    layer: string,
    name: string,
  ): Json | undefined {
    if (set && name in set) return set[name] ?? undefined;

    return this.style?.layers.find((l) => l.id === layer)?.[group]?.[name];
  }

  /** @internal The one value style layer `layer` has in `group`: as set (`set`), else as the style has it; undefined:
   * none (set to `null` too) */
  protected valueOf(set: ReadonlyMap<string, Json>, group: 'filter', layer: string): Json | undefined {
    if (set.has(layer)) return set.get(layer) ?? undefined;

    return this.style?.layers.find((l) => l.id === layer)?.[group] ?? undefined;
  }

  /** @internal Streams its tiles from now on, as `loading` says (called again: a new reach, its tiles kept) */
  setLoading(loading: VectorTileLoading): void {
    this.loading = loading;
    if (this.id >= 0) this.sendLoading(this.map.engine, this.id);
  }

  private sendLoading(engine: Engine, id: number): void {
    if (!this.loading) return;

    const { maxzoom, reach, tasks } = this.loading;

    engine.setVectorTileTasks(id, tasks);
    engine.setVectorTileLoading(id, maxzoom, this.wholeView ? Number.POSITIVE_INFINITY : reach);
  }

  /** @internal Its style as loaded (`VectorLayerStyleInput`): drawn, broadcast by the engine to its tasks, the properties
   * the application set before applied over it */
  setVectorStyle(style: VectorLayerStyleInput): void {
    this.style = style;
    this.changedStyle = undefined;
    this.extrusions = style.layers.filter((layer) => layer.type === 'fill-extrusion');
    this.followBuildings();
    if (this.id >= 0) this.sendStyle(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** Its style, then the properties the application set, to the engine */
  private sendStyle(engine: Engine, id: number): void {
    if (!this.style) return;

    const { layers, lit, tiles, maxzoom, roofs } = this.style;

    engine.setVectorTileLayer(id, JSON.stringify(layers), lit, tiles, maxzoom, roofs, this.labels?.style);
    this.applyProperties(engine, id);
    this.linkLabels(engine, id);
  }

  /** @internal Its tiles' labels (`VectorTiles.labels`): `style`, the style's symbol and fill-extrusion layers, its
   * glyphs, its sprites' indexes and whether a label in a building stands on its roof (JSON, read by the tasks), shown
   * by `symbols`, their icons the images of the sprites given to the map's icons under `spritePrefix`. Its first
   * labels: its tiles stay, a labels task of each brings its labels; labels replacing others: its tiles cut again */
  setLabels(style: string, symbols: Layer, spritePrefix: string): void {
    this.labels = { style, symbols, spritePrefix };
    if (this.styleSent()) {
      this.map.engine.setVectorTileLabelStyle(this.id, style);
      this.linkLabels(this.map.engine, this.id);
    }
    this.map.requestRender();
  }

  /** @internal Whether it brings labels (`setLabels`) or is about to */
  get labelled(): boolean {
    return this.labels !== undefined || this.labelsComing;
  }

  /** @internal Its labels taken away (their symbol layer removed): the tiles cut again without them */
  dropLabels(): void {
    if (!this.labels) return;
    this.labels = undefined;
    if (this.id >= 0) this.sendStyle(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** The symbol layer of its labels named to the engine, once both layers have their ids */
  private linkLabels(engine: Engine, id: number): void {
    const symbols = this.labels?.symbols.id ?? -1;

    if (this.style && this.labels && symbols >= 0) engine.setVectorTileLabels(id, symbols, this.labels.spritePrefix);
  }

  /** @internal Tile `key` failed to come: the engine asks for it again after a pause */
  tileFailed(key: number): void {
    if (this.id >= 0) this.map.engine.vectorTileFailed(this.id, key);
  }

  /** @internal Tile `key` (or its styles alone, restyled), prepared by the workers: the engine uploads it on a coming
   * frame, within the frame's budget, unless it no longer wants it; `places` where its patterns are in the icon atlas
   * (its labels' icons the engine places itself) */
  setTile(key: number, { packed }: TileVectors, places: Float32Array): void {
    if (this.id < 0) return;
    this.map.engine.vectorTileArrived(this.id, key, packed, places);
    this.map.requestRender();
  }

  /** The feature a picking answered (no geometry: the tiles hold it cut): feature `index` of tile `node`, its
   * properties and style layer read by the engine from the tile's source tile; undefined for a tile let go since */
  featureAt(index: number, node?: number): VectorFeature | undefined {
    if (node === undefined || this.id < 0) return undefined;

    const read = this.map.engine.vectorFeature(this.id, node, index);
    const sublayer = read && this.style?.layers[read.sublayer];

    if (!read || !sublayer) return undefined;

    return {
      type: 'Feature',
      properties: read.properties,
      geometry: null,
      layer: sublayer.id,
      sourceLayer: read.sourceLayer,
    };
  }

  /** @internal Whether the layer is shown (`setVisible`) */
  get visible(): boolean {
    return this.shown;
  }

  setVisible(visible: boolean): void {
    this.shown = visible;
    this.sendShown(this.map.engine, this.id);
    this.whenShown.forEach((follow) => {
      follow();
    });
    this.followBuildings();
    this.map.requestRender();
  }

  /** Whether it shows at all */
  private sendShown(engine: Engine, id: number): void {
    engine.setVectorLayerShown(id, this.shown);
  }

  /** @internal Its first `under` style layers are drawn under the raster layers of the ground it is over, not over
   * them: the backgrounds of a style before its `raster` layers (`StyleRasters`), these being raster layers of the map
   * placed under it */
  setUnder(under: number): void {
    this.under = under;
    if (this.id >= 0) this.map.engine.setVectorLayerUnder(this.id, this.under);
  }

  /** @internal Whether the picking answers its features (`pickFeature`, `pick`, `'hoverfeature'`): not for a backdrop
   * (the map's basemap, a vector archive), which was an image before it was a vector layer */
  setPickable(pickable: boolean): void {
    this.pickable = pickable;
    if (this.id >= 0) this.map.engine.setVectorLayerPickable(this.id, this.pickable);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addVectorTiles();

    // Shown or not before its style
    this.sendShown(engine, id);
    if (!this.pickable) engine.setVectorLayerPickable(id, false);
    if (this.under > 0) engine.setVectorLayerUnder(id, this.under);
    this.sendStyle(engine, id);
    // Its settings
    this.applySettings(engine, id);
    // An engine made anew (after a device loss) numbers its tiles anew: the tasks in flight aborted, their answers
    // would be taken for other tiles
    this.loading?.abortAll();
    this.sendLoading(engine, id);

    return id;
  }

  /** @internal On a new engine, once every layer is there: its settings and its labels' layer sent again */
  override relink(engine: Engine): void {
    this.applySettings(engine, this.id);
    this.linkLabels(engine, this.id);
  }
}

/** Where a tile's patterns (`names`, its styles pointing at them by index) are in the icon atlas, as the engine's
 * `vectorTileArrived` takes them: five numbers each, x, y, width, height (texels) and pixel ratio, zeros for an image
 * the atlas does not have. The engine cuts them from the sprites given under `prefix` (`Icons.addSprites`) */
export const patternPlaces = (names: readonly string[], engine: Engine, prefix: string): Float32Array => {
  if (names.length === 0) return new Float32Array();

  // Undefined from the stand-in engine between a GPU loss and the next
  const places: Float32Array | undefined = engine.patternPlaces(prefix, [...names]);

  return places ?? new Float32Array(names.length * 5);
};

/** Milliseconds at least between two failures told of one layer's tiles: with a server down, every tile fails, and is
 * asked for again (the engine's layers do the same, `isard_map::map::failures::Outage`) */
const BETWEEN_FAILURES_MS = 60_000;

/**
 * What a vector layer's `VectorTiles` does for it (`VectorLayerCompanionsApi`, declared in Rust): its 3D buildings, its
 * patterns' places in the icon atlas, the page's side of its tiles' tasks (each run on the worker of its source tile,
 * its result handed to the engine).
 */
export class VectorLayerCompanions implements VectorLayerCompanionsApi {
  private readonly context: VectorTilesContext;
  private readonly vector: VectorLayerBase;
  /** The 3D buildings over the layer's ground (`buildings3d`) */
  private readonly buildings: Tiles3dLayer | undefined;
  /** The style's sprites among the map's icons, if a layer drawn has a pattern: waited for by the tiles that show
   * some */
  private readonly sprites: Promise<void>;
  /** Resolved once the style is loaded and sent to the engine; rejected if either fails, already reported then */
  private readonly loaded: Promise<void>;
  /** The layer's key in the workers, under which its style is broadcast */
  private readonly key: number;
  /** The tasks the engine started, by id, each aborted if the engine cancels it */
  private readonly inFlight = new InFlight();
  /** When a tile's failure was last told, and whether a tile arrived since */
  private toldAt: number | undefined;
  private arrivedSince = false;
  /** The page's side of the layer's tasks, which the engine starts after each frame */
  private readonly tasks: TaskHost = {
    broadcast: (_task, version, style) => {
      // `style` is a view of the engine's memory: posted as is, the whole memory would be copied to each worker
      this.context.broadcastLayerState('vectors', this.key, version, style.slice());
    },
    start: (_task, id, input, source, urgent) => {
      // The input is a view of the engine's memory: copied
      this.run(id, input.slice(), source, urgent).catch((error: unknown) => {
        report(error);
        this.vector.tileFailed(id);
      });
    },
    cancel: (_task, id) => this.inFlight.abort(id),
    forget: (_task, id) => this.inFlight.abort(id),
  };

  constructor(context: VectorTilesContext, vector: VectorLayerBase, options: VectorsOptions) {
    this.context = context;
    this.vector = vector;
    this.key = context.newLayerKey('vectors');
    this.buildings =
      options.buildings3d &&
      context.map.addTiles3d({ ...options.buildings3d, ...(options.before && { before: options.before }) });
    if (this.buildings) {
      vector.companions.push(this.buildings);
      vector.whenShown.push(() => this.buildings?.setShown(vector.visible));
      this.buildings.setFacades(options.facades ?? false);
      if (options.drape) this.buildings.setDrape(options.drape);
    }
    const hasPatterns = context.ready.then((loaded) => !context.destroyed() && this.sendStyle(loaded, options));

    this.loaded = hasPatterns.then(() => undefined);
    // Reported by the style's `ready`, or by `sendStyle`
    this.loaded.catch(() => undefined);
    // As the style; the sprites that did not load are reported by `VectorTiles`
    this.sprites = hasPatterns.then((some) => (some ? context.addSprites() : undefined)).catch(() => undefined);
    context.layers.add(vector);

    const refreshLabels = () => {
      context.labels.forEach((labels) => {
        labels.refresh();
      });
    };

    vector.whenRaised.push(refreshLabels);
    // The engine streams the tiles once the style is known (its source's deepest level)
    this.refresh();
    context.stopWith(vector, () => {
      this.inFlight.abortAll();
      context.forgetLayerKey(this.key);
      refreshLabels();
    });
  }

  styled(): Promise<void> {
    return this.loaded;
  }

  /** Gives the vector layer the style layers it draws, as the engine works them out: the style's that `layers` keeps,
   * then the application's own of the same source. Whether one is drawn with a pattern. A failure (`layers` or
   * `streets`, the application's functions) is reported here */
  private sendStyle(loaded: EngineStyle, options: VectorsOptions): boolean {
    try {
      return this.setStyle(loaded, options);
    } catch (error) {
      console.warn("isard: a vector layer's style", error);
      throw error;
    }
  }

  private setStyle(
    { style, engineStyle, rasters, tiles, maxzoom }: EngineStyle,
    { layers: keep = () => true, extraLayers = [], streets, roofs = 'data' }: VectorsOptions,
  ): boolean {
    const kept = keptLayers(style.layers, keep);

    this.addRasters(
      style.layers.filter((_, i) => kept[i]),
      rasters,
    );

    const { places, patterns } = engineStyle.drawnLayers(kept, JSON.stringify(extraLayers));
    const all = [...style.layers, ...extraLayers];
    const layers = Array.from(places).flatMap((place) => all[place] ?? []);
    // Their lines glowing at night by `streets`, else the engine's streets
    const lit = streets ? keptLayers(layers, streets) : new Uint8Array();

    this.vector.setVectorStyle({ layers, lit, tiles, maxzoom, roofs });

    return patterns;
  }

  /** The style's `raster` layers among `layers` (a hillshade, an ortho mixed with its vectors: `StyleRasters`) as
   * raster layers of the map under the vector layer, its companions (moved, hidden and removed with it), each at its
   * `raster-opacity` at the camera's zoom; the backgrounds before them drawn under them by the vector layer */
  private addRasters(layers: StyleLayer[], sources: LoadedStyle['rasters']): void {
    const { context, vector } = this;

    if (!layers.some((l) => l.type === 'raster') || context.destroyed() || !context.map.hasLayer(vector)) return;

    // The other layers by their type alone
    const given = layers.map((l) => (l.type === 'raster' ? l : { type: l.type }));
    // Read by the engine, which loaded the style: no module more is compiled
    const { StyleRasters } = loadedEngine();
    const styled = new StyleRasters(JSON.stringify(given), Object.keys(sources));
    const rasters = styled.sources().flatMap((name) => sources[name] ?? []);

    warnOfUnsupported(styled.unsupported());

    if (rasters.length === 0) {
      styled.free();

      return;
    }

    /** The map's layer of each raster layer of the style, once the zoom has shown it: one its zoom range hides (a
     * hillshade under a city) loads no tile, as MapLibre's */
    const shown: (RasterLayer | undefined)[] = rasters.map(() => undefined);
    const show = () => {
      const opacities = styled.opacities(context.map.getCamera().zoom);

      rasters.forEach((source, i) => {
        const opacity = vector.visible ? (opacities[i] ?? 0) : 0;
        const layer = shown[i];

        if (layer) {
          if (opacity !== layer.getStyle().opacity) layer.setStyle({ opacity });
        } else if (opacity > 0) {
          const added = context.map.addRaster({
            url: source.tiles,
            size: source.tileSize,
            maxZoom: source.maxzoom,
            opacity,
            // Under those after it in the style
            before: shown.slice(i + 1).find((above) => above !== undefined) ?? vector,
          });

          shown[i] = added;
          vector.companions.push(added);
        }
      });
    };

    show();

    const follow = context.map.on('move', show);

    vector.whenShown.push(show);

    vector.setUnder(styled.under());
    context.stopWith(vector, () => {
      follow();
      styled.free();
    });
  }

  refresh(): void {
    // Once the engine has the style: without it, it would ask for tiles no task can prepare
    this.loaded
      .then(() => this.context.ready)
      .then(({ maxzoom }) => {
        if (this.context.destroyed()) return;
        this.vector.setLoading({
          maxzoom,
          reach: this.context.map.quality.reach,
          tasks: this.tasks,
          abortAll: () => this.inFlight.abortAll(),
        });
      })
      // Reported where `loaded` fails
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

  /** Where 3D buildings stand over the source tile of key `source` (none known: the style's buildings kept) */
  private async coveredOver(source: bigint | undefined): Promise<{ covered?: Float64Array<ArrayBuffer> }> {
    if (!this.buildings || source === undefined) return {};

    // The tile in the Web Mercator square: its west and north edges, then its east and south ones
    const [west = 0, north = 0, east = 1, south = 1] = loadedEngine().tileKeyBounds(source);
    const covered = await this.buildings
      .coverage([longitude(west), latitude(south), longitude(east), latitude(north)])
      .catch(() => undefined);

    return covered?.length ? { covered: Float64Array.from(covered) } : {};
  }

  /** Tells that a tile failed: the first one, then once at most each `BETWEEN_FAILURES_MS` and after others arrived */
  private tellFailure(error: unknown): void {
    const now = performance.now();

    if (this.toldAt !== undefined && !(this.arrivedSince && now - this.toldAt >= BETWEEN_FAILURES_MS)) return;
    this.toldAt = now;
    this.arrivedSince = false;
    this.context.map.failed(error, { layer: this.vector.worksFor ?? this.vector }, (e) =>
      console.warn(`${String(e)} (the next failed tiles not reported)`),
    );
  }

  /** Task `id` run on the worker of its source tile (`source`: its key, the task's affinity), its result handed to the
   * engine; a failure told to the engine, which asks for the tile again after a pause */
  private async run(
    id: number,
    input: Uint8Array<ArrayBuffer>,
    source: bigint | undefined,
    urgent: boolean,
  ): Promise<void> {
    const controller = this.inFlight.start(id);

    try {
      const covered = await this.coveredOver(source);

      const result = await this.context
        .runTileTask(
          {
            task: 'vectors',
            key: this.key,
            input,
            // 'low' for the others: a browser that gives `fetch` one priority for 'high' and 'auto' (Chrome) would hand
            // its connections to the tiles in any order, a tile far away before the ones at the screen's center
            priority: urgent ? 'high' : 'low',
            ...covered,
          },
          controller.signal,
          source,
        )
        .catch((error: unknown) => {
          const cancelled = error instanceof DOMException && error.name === 'AbortError';

          if (!cancelled) this.tellFailure(error);

          return undefined;
        });

      // Its patterns' images given to the engine before it (as MapLibre's tiles wait for the images they show); a tile
      // without patterns does not wait for the sprites
      if (result?.task === 'vectors' && result.attached.length > 0) await this.sprites;
      if (controller.signal.aborted) return;
      if (result?.task !== 'vectors') {
        this.vector.tileFailed(id);

        return;
      }
      this.arrivedSince = true;

      const { engine } = this.context.map;
      const vectors = { packed: result.words, patterns: result.attached };

      this.vector.setTile(id, vectors, patternPlaces(vectors.patterns, engine, this.context.iconPrefix));
    } finally {
      this.inFlight.ended(id, controller);
    }
  }
}
