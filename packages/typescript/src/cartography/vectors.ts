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
import type { Engine } from '../wasm/isard_webgpu.js';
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
 * frames, not all in the one (copying a tile's buffers to the GPU takes milliseconds) */
const UPLOAD_MS = 4;

interface Tile {
  /** Its number in the engine: tiles are numbered for picking in this order */
  key: number;
  /** What picking needs (its geometry and styles are the engine's only: an engine made anew asks the tiles again) */
  vectors: Pick<TileVectors, 'properties' | 'sublayer'>;
}

/** The sublayers drawn on the ground, which a raster layer can drape (`VectorLayer.setDraped`) */
const FLAT: ReadonlySet<VectorSublayer['kind']> = new Set(['fill', 'line']);

/** Tiles out of view kept on the GPU at most, past the map's memory budget (a zoom out and in again, a pan back) */
const PARKED_TILES = 256;

export class VectorLayer extends Layer {
  private readonly tiles = new Map<string, Tile>();
  /** The tiles out of view the engine keeps on the GPU (`removeTile`), the oldest first: shown again without being cut
   * nor uploaded if the view comes back to them (`restoreTile`); the engine unloads them past the map's memory budget */
  private readonly parked = new Map<string, Tile>();
  /** The tiles waiting for their upload (`UPLOAD_MS` a frame), each with what resolves its `setTile` */
  private readonly queue = new Map<string, { vectors: TileVectors; uploaded: () => void }>();
  private flushing = false;
  private sublayers: VectorSublayer[] = [];
  private nextKey = 0;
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
  /** @internal Asks the workers for the tiles in view again (set by its `VectorTiles`): an engine made anew has none */
  recut: (() => void) | undefined;
  /** @internal Asks for the tiles in view (set by its `VectorTiles`): those of a new quality */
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

  /** Keys of the tiles held (`z/x/y`) */
  get tileKeys(): string[] {
    return [...this.tiles.keys()];
  }

  /** @internal Sets the style layers drawn, in order (the tiles' sublayers) */
  setSublayers(sublayers: VectorSublayer[]): void {
    this.sublayers = sublayers;
    this.sendSublayers(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** @internal Adds or replaces a tile, cut by the workers (and made ready for the GPU there, with its mesh): uploaded
   * on a coming frame, within its share of the frame (`UPLOAD_MS`); resolves once it is (or once dropped meanwhile) */
  setTile(tile: string, vectors: TileVectors): Promise<void> {
    if (this.removed) return Promise.resolve();
    // The map not idle until it is uploaded
    return this.map.track(
      new Promise((uploaded) => {
        // A newer cut of a tile still waiting takes its place
        this.queue.get(tile)?.uploaded();
        this.queue.set(tile, { vectors, uploaded });
        this.flushSoon();
      }),
    );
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

    for (const [tile, waiting] of this.queue) {
      this.upload(tile, waiting.vectors);
      this.queue.delete(tile);
      waiting.uploaded();
      if (performance.now() - start > UPLOAD_MS) break;
    }
    if (this.queue.size > 0) this.flushSoon();
    this.map.requestRender();
  }

  /** Sends a tile to the engine (its blocks whole, mapped at their buffer's creation); its key */
  private upload(tile: string, vectors: TileVectors): number {
    const key = this.tiles.get(tile)?.key ?? this.parked.get(tile)?.key ?? this.nextKey++;
    const { properties, sublayer } = vectors;

    this.parked.delete(tile);
    this.tiles.set(tile, { key, vectors: { properties, sublayer } });
    this.sendTile(this.map.engine, this.id, key, vectors);

    return key;
  }

  /** @internal New styles of a tile's features, as the workers evaluated them (the same features: the engine ignores
   * others), their patterns' places in the icon atlas (`patternPlaces`) */
  setTileStyles(tile: string, styles: Float32Array, places: Float32Array): void {
    const waiting = this.queue.get(tile);

    // Not uploaded yet: uploaded with them
    if (waiting) {
      waiting.vectors.styles = styles;
      waiting.vectors.places = places;

      return;
    }

    const t = this.tiles.get(tile);

    if (!t) return;
    this.map.engine.setVectorTileStyles(this.id, t.key, styles, places);
    this.map.requestRender();
  }

  override remove(): void {
    super.remove();
    this.dispose();
  }

  /** @internal The tiles waiting resolved (dropped), none held */
  override dispose(): void {
    this.queue.forEach((waiting) => {
      waiting.uploaded();
    });
    this.queue.clear();
    this.tiles.clear();
    this.parked.clear();
  }

  /** @internal */
  removeTile(tile: string): void {
    this.queue.get(tile)?.uploaded();
    this.queue.delete(tile);

    const t = this.tiles.get(tile);

    if (!t) return;
    this.tiles.delete(tile);
    // Kept by the engine, not drawn; the oldest freed past `PARKED_TILES`
    this.parked.set(tile, t);
    this.map.engine.removeVectorTile(this.id, t.key, true);
    if (this.parked.size > PARKED_TILES) {
      const [oldest] = this.parked;

      if (oldest) this.forget(...oldest);
    }
    this.map.requestRender();
  }

  /** @internal Shows again a tile out of view the engine kept (`removeTile`): false if it is not kept (never, or
   * unloaded since), the tile to be cut and uploaded */
  restoreTile(tile: string): boolean {
    const t = this.parked.get(tile);

    if (!t) return false;
    this.parked.delete(tile);
    if (!this.map.engine.restoreVectorTile(this.id, t.key)) return false;
    this.tiles.set(tile, t);
    this.map.requestRender();

    return true;
  }

  /** @internal The tiles kept out of view freed: cut under another style, they would come back with its old one */
  forgetParked(): void {
    [...this.parked].forEach(([tile, t]) => {
      this.forget(tile, t);
    });
  }

  /** A tile kept out of view freed */
  private forget(tile: string, t: Tile): void {
    this.parked.delete(tile);
    this.map.engine.removeVectorTile(this.id, t.key, false);
  }

  /** The feature of a picked index (no geometry: the tiles hold it cut), its properties and style layer. Tiles are
   * numbered one after the other, in the order they were first added */
  featureAt(index: number): VectorFeature | undefined {
    const tiles = [...this.tiles.values()].sort((a, b) => a.key - b.key);
    // The tile holding the index, and the index among its features (one pass, the features of the tiles before
    // taken off)
    const { tile, rest } = tiles.reduce<{ tile?: Tile; rest: number }>(
      (found, t) => {
        if (found.tile) return found;

        const count = t.vectors.properties.length;

        return found.rest < count ? { tile: t, rest: found.rest } : { rest: found.rest - count };
      },
      { rest: index },
    );

    if (!tile) return undefined;

    const properties = tile.vectors.properties[rest];
    const sublayer = this.sublayers[tile.vectors.sublayer[rest] ?? -1];

    if (properties === undefined || !sublayer) return undefined;

    return { type: 'Feature', properties, geometry: null, layer: sublayer.id, sourceLayer: sublayer.sourceLayer };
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

  /** A tile to the engine: its mesh uploaded as it is, or without one its geometry, which the engine makes ready */
  private sendTile(engine: Engine, id: number, key: number, vectors: TileVectors): void {
    const { fills, lines, circles, styles, places, sublayer, mesh } = vectors;

    if (mesh) {
      engine.setVectorTileMesh(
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
    } else {
      engine.setVectorTile(
        id,
        key,
        fills.points,
        fills.ringStart,
        fills.polygonStart,
        fills.feature,
        fills.fillStart,
        lines.points,
        lines.start,
        lines.feature,
        lines.lineStart,
        sublayer,
        vectors.tile ?? new Float64Array(),
        fills.roofs ?? new Uint8Array(),
        fills.roofHeights ?? new Float32Array(),
        fills.roofOutlines ?? new Float64Array(),
        fills.roofOutlineStart ?? new Uint32Array(),
        fills.roofMetres ?? 0,
      );
    }
    // The circles' points, once the tile is there
    if (circles) engine.setVectorTilePoints(id, key, circles.points, circles.feature, circles.circleStart);
    engine.setVectorTileStyles(id, key, styles, places ?? new Float32Array());
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addVectorTiles();

    this.sendSublayers(engine, id);
    engine.setFacades(id, this.facades);
    // A raster created before (on a new engine, the map relinks once every layer is there)
    sendDrape(engine, id, this.drape);
    // An engine made anew (after a device loss): its tiles cut again by the workers, once
    // the layer has its id there. Keeping their geometry here would double the memory they take
    this.dispose();
    queueMicrotask(() => this.recut?.());

    return id;
  }
  /** @internal On a new engine, the raster may come after the layer: draped once both are there */
  override relink(engine: Engine): void {
    sendDrape(engine, this.id, this.drape);
  }
}
