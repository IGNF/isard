/**
 * The fills and lines of a MapLibre style drawn as geometry, tile by tile (`VectorTiles.vectors`), instead of into the
 * images of a raster layer: sharp at any zoom and pitch, on the relief, picked by feature, restyled without cutting the
 * tiles again. The workers cut each vector tile into polygons and lines and style its features; the engine draws the
 * style's layers in their order, each over its zoom range.
 */

import type { Tiles3dLayer } from '../city/tiles3d.ts';
import { type Feature, type Size, stops } from '../data/features.ts';
import type { TileVectors } from '../decoding/basemap/protocol.ts';
import { Layer, sendDrape } from '../layers/layers.ts';
import type { Drape, LayerHost } from '../types.ts';
import type { Engine, VectorTileLoader } from '../wasm/isard_webgpu.js';
import type { RasterLayer } from './raster.ts';

/** A style layer as the engine draws it: its kind, zoom range, visibility and dashes (dash, gap, dash, gap, in line
 * widths; zeros: solid) */
export interface VectorSublayer {
  /** The style layer's id */
  id: string;
  /** Its source layer, if any (not for a background) */
  sourceLayer: string | undefined;
  kind: 'fill' | 'line' | 'extrusion' | 'circle';
  minZoom: number;
  maxZoom: number;
  visible: boolean;
  /** Its opacity when it depends on the zoom only, evaluated at the camera's zoom (else 1: the features' colors hold
   * it) */
  opacity: Size;
  dash: [number, number, number, number];
  /** The caps of its lines' ends (`line-cap`) */
  cap: 'butt' | 'round' | 'square';
  /** The joins of its lines' pieces (`line-join`), a miter longer than `miterLimit` line widths bevelled
   * (`line-miter-limit`); round and 2 if left out */
  join?: 'miter' | 'bevel' | 'round';
  miterLimit?: number;
  /** How far its fills or lines move along the ground (`fill-translate`, `line-translate`: CSS pixels at the camera's
   * zoom, x east, y south), or in the screen's directions (`*-translate-anchor`); none and `map` if left out */
  translate?: [number, number];
  translateAnchor?: 'map' | 'viewport';
  /** Its fills have patterns (`fill-pattern`, `background-pattern`): over the relief, the engine finds the ground under
   * them */
  patterned?: boolean;
  /** Its lines glow at night (the streets: its id names a road, not its casing; `setSun`) */
  lit: boolean;
}

/** The properties of a picked feature, with the style layer that drew it */
export type VectorFeature = Feature<Record<string, unknown>> & { layer: string; sourceLayer: string | undefined };

/** The main thread's time a frame gives to uploading tiles (ms): tiles arriving together are uploaded over several
 * frames, not all in the one (copying a tile's buffers to the GPU takes milliseconds). The engine's `UPLOAD_MS`
 * (`isard_graphic_engine::renderer::frame`), the other layers' total, until the vector tiles arrive in Rust */
const UPLOAD_MS = 4;

/** A tile the engine holds, by its key there */
interface Tile {
  /** Its level, column and row */
  tile: [z: number, x: number, y: number];
}

/** How the engine streams the layer's tiles (`setVectorTileLoading`): the levels with content from `firstLevel`, the
 * deepest drawn, how far toward the horizon (the quality's reach), what downloads and prepares them, and what aborts
 * every download in flight (an engine made anew numbers its tiles anew: an answer for a former number would be taken
 * for another tile) */
export interface VectorTileLoading {
  firstLevel: number;
  deepest: number;
  reach: number;
  loader: VectorTileLoader;
  abortAll: () => void;
}

/** The sublayers drawn on the ground, which a raster layer can drape (`VectorLayer.setDraped`) */
const FLAT: ReadonlySet<VectorSublayer['kind']> = new Set(['fill', 'line']);

export class VectorLayer extends Layer {
  /** The tiles the engine holds, drawn or kept out of view, by their key there; told when it lets one go
   * (`forgetTile`) */
  private readonly tiles = new Map<number, Tile>();
  /** The tiles waiting for their upload (`UPLOAD_MS` a frame), by key, each with what resolves its `setTile` */
  private readonly queue = new Map<
    number,
    { tile: Tile['tile']; vectors: TileVectors; uploaded: (installed: boolean) => void }
  >();
  /** How the engine streams its tiles, sent again to an engine made anew */
  private loading: VectorTileLoading | undefined;
  private flushing = false;
  private sublayers: VectorSublayer[] = [];
  /** The whole layer shown (`setVisible`), over each style layer's visibility */
  private shown = true;
  /** Its buildings' walls show their windows (`setFacades`) */
  private facades = false;
  /** A raster layer draped on its buildings (`setDrape`) */
  private drape: Drape | undefined = undefined;
  /** @internal Resolved once the style is loaded and its layers drawn known (set by its `VectorTiles`) */
  styled: Promise<void> = Promise.resolve();
  /** @internal Changes a property of a style layer drawn (set by its `VectorTiles`) */
  restyle: ((layer: string, group: 'paint' | 'layout', name: string, value: unknown) => void) | undefined;
  /** @internal Its fills and lines draped or not, its tiles as far as the quality reaches (set by its `VectorTiles`) */
  refresh: (() => void) | undefined;
  /** The 3D buildings drawn in place of its raised ones (`vectors({ buildings3d })`), for `map.pickFeature` */
  buildings3d: Tiles3dLayer | undefined;

  /** @internal */
  constructor(map: LayerHost) {
    super(map);
  }

  /** @internal Its tiles as far as the map's quality reaches, its fills and lines draped or not over the relief */
  override qualityChanged(): void {
    this.refresh?.();
  }

  /** @internal Its fills and lines draped or not over the relief (`vectors`) */
  override reliefChanged(): void {
    this.refresh?.();
  }

  /** Its fills and lines drawn into raster tiles draped on the ground in its place (`vectors` over the relief at the
   * medium and low qualities): a companion, shown, moved and removed with it */
  private draped: RasterLayer | undefined;

  /** @internal Its fills and lines draped by `raster`, or drawn as geometry again (undefined); the one before removed */
  setDraped(raster: RasterLayer | undefined): void {
    if (this.draped) {
      this.companions.splice(this.companions.indexOf(this.draped), 1);
      this.draped.remove();
    }
    this.draped = raster;
    if (raster) {
      this.companions.push(raster);
      raster.setStyle({ opacity: this.shown ? 1 : 0 });
    }
    this.sendSublayers(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** @internal Whether its fills and lines are draped (`setDraped`) */
  get isDraped(): boolean {
    return this.draped !== undefined;
  }

  /** Resolves once the style is loaded, its layers drawn known (`layers`), and the map has drawn the layer; rejected
   * if the style fails */
  override get ready(): Promise<void> {
    return this.styled.then(() => super.ready);
  }

  /** The style layers drawn, in order */
  get layers(): readonly VectorSublayer[] {
    return this.sublayers;
  }

  /** Keys of the tiles drawn (`z/x/y`) */
  get tileKeys(): string[] {
    return this.drawnTiles().map(([, { tile }]) => tile.join('/'));
  }

  /** @internal The tiles the engine draws, by key, in its order (that of the picking's numbers) */
  drawnTiles(): [number, Tile][] {
    if (this.id < 0) return [];

    return [...this.map.engine.vectorTilesDrawn(this.id)].flatMap((key) => {
      const tile = this.tiles.get(key);

      return tile ? [[key, tile]] : [];
    });
  }

  /** @internal Streams its tiles from now on, as `loading` says (called again: a new reach, its tiles kept) */
  setLoading(loading: VectorTileLoading): void {
    this.loading = loading;
    if (this.id >= 0) this.sendLoading(this.map.engine, this.id);
  }

  private sendLoading(engine: Engine, id: number): void {
    if (!this.loading) return;

    const { firstLevel, deepest, reach, loader } = this.loading;

    engine.setVectorTileLoader(id, loader);
    engine.setVectorTileLoading(id, firstLevel, deepest, reach);
  }

  /** @internal Its tiles cut again (a style that changes what they hold): those drawn stay until their new cut is
   * there */
  recutTiles(): void {
    if (this.id >= 0) this.map.engine.forgetVectorTiles(this.id, true);
  }

  /** @internal Its tiles kept out of view let go (restyled, they would come back with the former style) */
  forgetKeptTiles(): void {
    if (this.id >= 0) this.map.engine.forgetVectorTiles(this.id, false);
  }

  /** @internal Whether the engine keeps the bytes of source tile `tile` (level, column, row): a tile cut from it need
   * not bring them */
  hasSource([z, x, y]: Tile['tile']): boolean {
    return this.id >= 0 && this.map.engine.hasVectorTileSource(this.id, z, x, y);
  }

  /** @internal Tile `key` failed to come: the engine asks for it again after a pause */
  tileFailed(key: number): void {
    if (this.id >= 0) this.map.engine.vectorTileFailed(this.id, key);
  }

  /** @internal Sets the style layers drawn, in order (the tiles' sublayers) */
  setSublayers(sublayers: VectorSublayer[]): void {
    this.sublayers = sublayers;
    this.sendSublayers(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** @internal Adds or replaces tile `key` (`tile` its level, column and row), cut by the workers (and made ready for
   * the GPU there, with its mesh): uploaded on a coming frame, within its share of the frame (`UPLOAD_MS`); resolves
   * once it is (true), or once dropped meanwhile or no longer wanted by the engine (false) */
  setTile(key: number, tile: Tile['tile'], vectors: TileVectors): Promise<boolean> {
    if (this.removed) return Promise.resolve(false);
    // The map not idle until it is uploaded
    return this.map.track(
      new Promise((uploaded) => {
        // A newer cut of a tile still waiting takes its place
        this.queue.get(key)?.uploaded(false);
        this.queue.set(key, { tile, vectors, uploaded });
        this.flushSoon();
      }),
    );
  }

  /** @internal Tile `key` no longer wanted: dropped if it waits for its upload */
  cancelTile(key: number): void {
    this.queue.get(key)?.uploaded(false);
    this.queue.delete(key);
  }

  /** @internal The engine let go of tile `key`: what picking kept of it goes too */
  forgetTile(key: number): void {
    this.cancelTile(key);
    this.tiles.delete(key);
  }

  /** Uploads the waiting tiles on the next frame */
  private flushSoon(): void {
    if (this.flushing) return;
    this.flushing = true;
    requestAnimationFrame(() => {
      this.flushing = false;
      this.flush();
    });
  }

  /** Uploads waiting tiles for `UPLOAD_MS` at most (one at least), the rest on the next frames; a tile's `setTile`
   * resolves once it is there */
  private flush(): void {
    // Removed meanwhile, or between two engines (the new one asks for the tiles again)
    if (this.id < 0) return;

    const start = performance.now();

    for (const [key, waiting] of this.queue) {
      this.queue.delete(key);
      waiting.uploaded(this.upload(key, waiting.tile, waiting.vectors));
      if (performance.now() - start > UPLOAD_MS) break;
    }
    if (this.queue.size > 0) this.flushSoon();
    this.map.requestRender();
  }

  /** Sends a tile to the engine (its blocks whole, mapped at their buffer's creation); whether the engine took it
   * (not if it no longer wants it) */
  private upload(key: number, tile: Tile['tile'], vectors: TileVectors): boolean {
    const { source } = vectors;

    // Cut without its source tile's bytes, which the engine let go meanwhile: asked for again, with them
    if (!source.bytes && !this.hasSource(source.tile)) {
      this.tileFailed(key);

      return false;
    }
    if (!this.sendTile(this.map.engine, this.id, key, vectors)) return false;

    // Its geometry, styles and the bytes its features are read from are the engine's only (an engine made anew asks
    // the tiles again)
    this.tiles.set(key, { tile });

    return true;
  }

  /** @internal New styles of a tile's features, as the workers evaluated them (the same features: the engine ignores
   * others), their patterns' places in the icon atlas (`patternPlaces`) */
  setTileStyles(key: number, tile: Tile['tile'], styles: Float32Array, places: Float32Array): void {
    const same = (other: Tile['tile'] | undefined) => other?.every((n, i) => n === tile[i]) === true;
    const waiting = this.queue.get(key);

    // Not uploaded yet: uploaded with them (the key may have gone to another tile meanwhile)
    if (waiting) {
      if (!same(waiting.tile)) return;
      waiting.vectors.styles = styles;
      waiting.vectors.places = places;

      return;
    }

    if (!same(this.tiles.get(key)?.tile)) return;
    this.map.engine.setVectorTileStyles(this.id, key, styles, places);
    this.map.requestRender();
  }

  override remove(): void {
    super.remove();
    this.dispose();
  }

  /** @internal The tiles waiting resolved (dropped), none held */
  override dispose(): void {
    this.queue.forEach((waiting) => {
      waiting.uploaded(false);
    });
    this.queue.clear();
    this.tiles.clear();
  }

  /** The feature a picking answered (no geometry: the tiles hold it cut): feature `index` of tile `node`, its
   * properties and style layer read by the engine from the tile's source tile; undefined for a tile let go since */
  featureAt(index: number, node?: number): VectorFeature | undefined {
    if (node === undefined || this.id < 0) return undefined;

    const read = this.map.engine.vectorFeature(this.id, node, index);
    const sublayer = read && this.sublayers[read.sublayer];

    if (!read || !sublayer) return undefined;

    return {
      type: 'Feature',
      properties: read.properties,
      geometry: null,
      layer: sublayer.id,
      sourceLayer: read.sourceLayer,
    };
  }

  /** Changes a paint property of a style layer drawn, as MapLibre's `setPaintProperty`: the tiles are restyled, not cut
   * again */
  setPaintProperty(layer: string, name: string, value: unknown): void {
    this.restyle?.(layer, 'paint', name, value);
  }

  /** Changes a layout property of a style layer drawn (`visibility`: shown or hidden at once), as MapLibre's
   * `setLayoutProperty` */
  setLayoutProperty(layer: string, name: string, value: unknown): void {
    this.restyle?.(layer, 'layout', name, value);
  }

  /** Whether its buildings' walls show their windows: glass by day, some lit at night (only the lit ones without) */
  setFacades(facades: boolean): void {
    this.facades = facades;
    this.map.engine.setFacades(this.id, facades);
    // Its 3D buildings' walls too
    this.buildings3d?.setFacades(facades);
    this.map.requestRender();
  }

  /** A raster layer draped on its buildings, their roofs by default (see `Drape`); undefined: none. Its 3D buildings'
   * too */
  setDrape(drape: Drape | undefined): void {
    this.drape = drape;
    sendDrape(this.map.engine, this.id, drape);
    this.buildings3d?.setDrape(drape);
    this.map.requestRender();
  }

  setVisible(visible: boolean): void {
    this.shown = visible;
    this.draped?.setStyle({ opacity: visible ? 1 : 0 });
    this.sendSublayers(this.map.engine, this.id);
    this.map.requestRender();
  }

  private sendSublayers(engine: Engine, id: number): void {
    const s = this.sublayers;

    engine.setVectorSublayers(
      id,
      Uint8Array.from(s, (l) => ({ fill: 0, line: 1, extrusion: 2, circle: 3 })[l.kind]),
      Float64Array.from(s.flatMap((l) => [l.minZoom, l.maxZoom])),
      // Its fills and lines draped: drawn by its companion
      Uint8Array.from(s, (l) => (l.visible && this.shown && !(this.draped && FLAT.has(l.kind)) ? 1 : 0)),
      Float32Array.from(s.flatMap((l) => l.dash)),
      Float32Array.from(s.flatMap((l) => stops(l.opacity))),
      Uint8Array.from(s, (l) => ({ butt: 0, round: 1, square: 2 })[l.cap]),
      Uint8Array.from(s, (l) => (l.lit ? 1 : 0)),
      Float32Array.from(s.flatMap((l) => [{ round: 0, miter: 1, bevel: 2 }[l.join ?? 'round'], l.miterLimit ?? 2])),
      Float32Array.from(s.flatMap((l) => [...(l.translate ?? [0, 0]), l.translateAnchor === 'viewport' ? 1 : 0])),
      Uint8Array.from(s, (l) => (l.patterned ? 1 : 0)),
    );
  }

  /** A tile to the engine: its mesh uploaded as the workers made it; whether the engine took it */
  private sendTile(engine: Engine, id: number, key: number, vectors: TileVectors): boolean {
    const { fills, circles, styles, places, sublayer, mesh, source, layerNames, features } = vectors;
    const installed = engine.setVectorTileMesh(
      id,
      key,
      fills.points,
      fills.ringStart,
      fills.polygonStart,
      fills.feature,
      fills.fillStart,
      mesh.vertices,
      mesh.indices,
      mesh.fillRanges,
      mesh.prism,
      mesh.pieces,
      mesh.lineTable,
      mesh.lineRanges,
      mesh.blocks,
      mesh.blockIndices,
      mesh.blockRanges,
      mesh.bounds,
      sublayer,
    );
    if (!installed) return false;
    // Its source tile's bytes, given once, kept by the engine for the tiles cut from it (the picking reads there)
    engine.setVectorTileFeatures(id, key, Uint32Array.from(source.tile), source.bytes, layerNames, features);
    // The circles' points, once the tile is there
    if (circles) engine.setVectorTilePoints(id, key, circles.points, circles.feature, circles.circleStart);
    engine.setVectorTileStyles(id, key, styles, places ?? new Float32Array());

    return true;
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addVectorTiles();

    this.sendSublayers(engine, id);
    engine.setFacades(id, this.facades);
    // A raster created before (on a new engine, the map relinks once every layer is there)
    sendDrape(engine, id, this.drape);
    // An engine made anew (after a device loss): its tiles streamed again, cut again by the workers. Keeping their
    // geometry here would double the memory they take
    this.dispose();
    this.loading?.abortAll();
    this.sendLoading(engine, id);

    return id;
  }
  /** @internal On a new engine, the raster may come after the layer: draped once both are there */
  override relink(engine: Engine): void {
    sendDrape(engine, this.id, this.drape);
  }
}
