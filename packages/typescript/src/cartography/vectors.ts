/**
 * The fills and lines of a MapLibre style drawn as geometry, tile by tile (`VectorTiles.vectors`), instead of into the
 * images of a raster layer: sharp at any zoom and pitch, on the relief, picked by feature, restyled without cutting the
 * tiles again. The workers cut each vector tile into polygons and lines and style its features; the engine draws the
 * style's layers in their order, each over its zoom range.
 */

import type { RoofMode } from '../city/roofs.ts';
import type { Tiles3dLayer } from '../city/tiles3d.ts';
import type { Feature } from '../data/features.ts';
import type { TileVectors } from '../decoding/basemap/protocol.ts';
import { Layer, sendDrape } from '../layers/layers.ts';
import type { StyleLayer } from '../style/vectorstyle.ts';
import type { Drape, LayerHost } from '../types.ts';
import type { Engine, VectorTileTaskHost } from '../wasm/isard_webgpu.js';
import type { RasterLayer } from './raster.ts';

/** The properties of a picked feature, with the style layer that drew it */
export type VectorFeature = Feature<Record<string, unknown>> & { layer: string; sourceLayer: string | undefined };

/** A tile the engine holds, by its key there */
export interface Tile {
  /** Its level, column and row */
  tile: [z: number, x: number, y: number];
  /** The tile it is cut from (its own, or that of the source's deepest level past it): level, column, row */
  source: [z: number, x: number, y: number];
  /** Its task's input, as the engine made it: asked again for its styles alone */
  input: Uint8Array;
}

/** The style a layer's tiles are cut under, broadcast by the engine to its tasks (`setVectorTileStyle`) */
export interface TaskStyle {
  /** Its style layers drawn as the workers cut them (draped fills and lines filtered out) */
  layers: readonly StyleLayer[];
  /** The source's tile URL (`{z}`, `{x}`, `{y}`) */
  tiles: string;
  /** The source's deepest level */
  maxzoom: number;
  roofs: RoofMode;
}

/** How the engine streams the layer's tiles (`setVectorTileLoading`): the levels with content from `firstLevel`, the
 * deepest drawn, how far toward the horizon (the quality's reach), where its tasks run (the page's side of its `Tasks`:
 * the basemap workers), and what aborts every task in flight (an engine made anew numbers its tiles anew: an answer for a former number would be taken
 * for another tile) */
export interface VectorTileLoading {
  firstLevel: number;
  deepest: number;
  reach: number;
  tasks: VectorTileTaskHost;
  abortAll: () => void;
}

export class VectorLayer extends Layer {
  /** The tiles the engine holds, drawn or kept out of view, by their key there; told when it lets one go
   * (`forgetTile`) */
  private readonly tiles = new Map<number, Tile>();
  /** How the engine streams its tiles, sent again to an engine made anew */
  private loading: VectorTileLoading | undefined;
  /** The style its tiles are cut under, sent again to an engine made anew */
  private taskStyle: TaskStyle | undefined;
  /** The style layers drawn, in order (the tiles' sublayers) */
  private styleLayers: readonly StyleLayer[] = [];
  /** Per style layer, whether its lines glow at night (the `streets` option); empty: the streets (`isStreet`) */
  private lit: Uint8Array = new Uint8Array();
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
    this.sendShown(this.map.engine, this.id);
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
  get layers(): readonly StyleLayer[] {
    return this.styleLayers;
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

    const { firstLevel, deepest, reach, tasks } = this.loading;

    engine.setVectorTileTasks(id, tasks);
    this.sendTaskStyle(engine, id);
    engine.setVectorTileLoading(id, firstLevel, deepest, reach);
  }

  /** @internal The style its tiles are cut under from now on, broadcast by the engine to its tasks; the tiles asked
   * from now on are cut under it */
  setTaskStyle(style: TaskStyle): void {
    this.taskStyle = style;
    if (this.id >= 0 && this.loading) this.sendTaskStyle(this.map.engine, this.id);
  }

  private sendTaskStyle(engine: Engine, id: number): void {
    if (!this.taskStyle) return;

    const { layers, tiles, maxzoom, roofs } = this.taskStyle;

    engine.setVectorTileStyle(id, JSON.stringify(layers), tiles, maxzoom, roofs);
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

  /** @internal Tile `key` failed to come: the engine asks for it again after a pause */
  tileFailed(key: number): void {
    if (this.id >= 0) this.map.engine.vectorTileFailed(this.id, key);
  }

  /** @internal Sets the style layers drawn, in order (the tiles' sublayers), and which of their lines glow at night
   * (`lit`, a number per layer; empty: the streets) */
  setStyleLayers(layers: readonly StyleLayer[], lit: Uint8Array): void {
    this.styleLayers = layers;
    this.lit = lit;
    this.sendStyleLayers(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** @internal Adds or replaces tile `key` (`tile`: where it is and its task's input), prepared by the workers: the
   * engine uploads it on a coming frame, within the frame's budget; whether it took it (not if it no longer wants it) */
  setTile(key: number, tile: Tile, { packed }: TileVectors, places: Float32Array): boolean {
    if (this.id < 0) return false;

    const taken = this.map.engine.vectorTileArrived(this.id, key, packed, places);

    // Its geometry, styles and the bytes its features are read from are the engine's only (an engine made anew asks
    // the tiles again)
    if (taken) this.tiles.set(key, tile);
    this.map.requestRender();

    return taken;
  }

  /** @internal The engine let go of tile `key`: what picking kept of it goes too */
  forgetTile(key: number): void {
    this.tiles.delete(key);
  }

  /** @internal New styles of a tile's features, as the workers evaluated them (the same features: the engine ignores
   * others), their patterns' places in the icon atlas (`patternPlaces`); a tile waiting for its upload in the engine
   * takes them with it */
  setTileStyles(key: number, input: Uint8Array, styles: Float32Array, places: Float32Array): void {
    if (this.tiles.get(key)?.input !== input) return;
    this.map.engine.setVectorTileStyles(this.id, key, styles, places);
    this.map.requestRender();
  }

  override remove(): void {
    super.remove();
    this.dispose();
  }

  /** @internal None of its tiles held */
  override dispose(): void {
    this.tiles.clear();
  }

  /** The feature a picking answered (no geometry: the tiles hold it cut): feature `index` of tile `node`, its
   * properties and style layer read by the engine from the tile's source tile; undefined for a tile let go since */
  featureAt(index: number, node?: number): VectorFeature | undefined {
    if (node === undefined || this.id < 0) return undefined;

    const read = this.map.engine.vectorFeature(this.id, node, index);
    const sublayer = read && this.styleLayers[read.sublayer];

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
    this.sendShown(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** Its style layers to the engine, which follows their values of the zoom at each frame */
  private sendStyleLayers(engine: Engine, id: number): void {
    engine.setVectorStyleLayers(id, JSON.stringify(this.styleLayers), this.lit);
  }

  /** Whether it shows at all, and whether its fills and lines are drawn by its draped companion instead */
  private sendShown(engine: Engine, id: number): void {
    engine.setVectorLayerShown(id, this.shown, this.draped !== undefined);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addVectorTiles();

    this.sendStyleLayers(engine, id);
    this.sendShown(engine, id);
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
