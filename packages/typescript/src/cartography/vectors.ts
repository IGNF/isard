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
import type { Json, StyleLayer } from '../style/vectorstyle.ts';
import type { Drape, LayerHost } from '../types.ts';
import type { Engine, VectorTileTaskHost } from '../wasm/isard_webgpu.js';
import type { RasterLayer } from './raster.ts';

/** The properties of a picked feature, with the style layer that drew it */
export type VectorFeature = Feature<Record<string, unknown>> & { layer: string; sourceLayer: string | undefined };

/** A layer's style, as its `VectorTiles` loaded it (`setVectorStyle`) */
export interface VectorLayerStyle {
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

/** The properties of a style layer the application changed (`setPaintProperty`, `setLayoutProperty`) */
interface ChangedProperties {
  paint: Record<string, Json>;
  layout: Record<string, Json>;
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
  /** How the engine streams its tiles, sent again to an engine made anew */
  private loading: VectorTileLoading | undefined;
  /** Its style as loaded, sent again to an engine made anew */
  private style: VectorLayerStyle | undefined;
  /** The properties the application changed, by style layer, sent again after the style to an engine made anew */
  private readonly changed = new Map<string, ChangedProperties>();
  /** The style layers as changed (`layers`), made again after a change */
  private changedLayers: readonly StyleLayer[] | undefined;
  /** The whole layer shown (`setVisible`), over each style layer's visibility */
  private shown = true;
  /** Its buildings' walls show their windows (`setFacades`) */
  private facades = false;
  /** A raster layer draped on its buildings (`setDrape`) */
  private drape: Drape | undefined = undefined;
  /** @internal Resolved once the style is loaded and its layers drawn known (set by its `VectorTiles`) */
  styled: Promise<void> = Promise.resolve();
  /** @internal A style layer's property changed: its fills and lines draped again if they are (set by its
   * `VectorTiles`) */
  restyled: (() => void) | undefined;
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

  /** The style layers drawn, in order, as the application changed them */
  get layers(): readonly StyleLayer[] {
    if (this.changedLayers) return this.changedLayers;

    const merged = (base: Record<string, Json> | undefined, set: Record<string, Json>) =>
      Object.fromEntries(Object.entries({ ...base, ...set }).filter(([, value]) => value !== null));
    const layers = (this.style?.layers ?? []).map((layer): StyleLayer => {
      const changed = this.changed.get(layer.id);

      return changed
        ? { ...layer, paint: merged(layer.paint, changed.paint), layout: merged(layer.layout, changed.layout) }
        : layer;
    });

    this.changedLayers = layers;

    return layers;
  }

  /** Keys of the tiles drawn (`z/x/y`) */
  get tileKeys(): string[] {
    if (this.id < 0) return [];

    const keys = this.map.engine.vectorTileKeys(this.id);

    return Array.from({ length: keys.length / 3 }, (_, i) => `${keys[3 * i]}/${keys[3 * i + 1]}/${keys[3 * i + 2]}`);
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
    engine.setVectorTileLoading(id, firstLevel, deepest, reach);
  }

  /** @internal Its style as loaded (`VectorLayerStyle`): drawn, broadcast by the engine to its tasks, the properties
   * the application changed before applied over it */
  setVectorStyle(style: VectorLayerStyle): void {
    this.style = style;
    this.changedLayers = undefined;
    if (this.id >= 0) this.sendStyle(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** Its style, then the properties the application changed, to the engine; a property of a style layer no longer
   * there reported */
  private sendStyle(engine: Engine, id: number): void {
    if (!this.style) return;

    const { layers, lit, tiles, maxzoom, roofs } = this.style;

    engine.setVectorTileLayer(id, JSON.stringify(layers), lit, tiles, maxzoom, roofs);
    this.changed.forEach((changed, layer) => {
      if (!layers.some((l) => l.id === layer)) {
        console.warn(`isard: no style layer "${layer}" in the vector layer's style: its properties not set`);

        return;
      }
      Object.entries(changed.paint).forEach(([name, value]) => {
        engine.setVectorPaintProperty(id, layer, name, JSON.stringify(value));
      });
      Object.entries(changed.layout).forEach(([name, value]) => {
        engine.setVectorLayoutProperty(id, layer, name, JSON.stringify(value));
      });
    });
  }

  /** @internal Tile `key` failed to come: the engine asks for it again after a pause */
  tileFailed(key: number): void {
    if (this.id >= 0) this.map.engine.vectorTileFailed(this.id, key);
  }

  /** @internal Tile `key` (or its styles alone, restyled), prepared by the workers: the engine uploads it on a coming
   * frame, within the frame's budget, unless it no longer wants it */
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

  /** Changes a paint property of a style layer drawn, as MapLibre's `setPaintProperty` (`null`: back to its default):
   * the tiles are restyled, not cut again (an outline added or taken away: cut again) */
  setPaintProperty(layer: string, name: string, value: Json): void {
    this.setProperty('paint', layer, name, value);
  }

  /** Changes a layout property of a style layer drawn (`visibility`: shown or hidden at once), as MapLibre's
   * `setLayoutProperty` */
  setLayoutProperty(layer: string, name: string, value: Json): void {
    this.setProperty('layout', layer, name, value);
  }

  /** Property `name` of `group` of style layer `layer` set to `value`, kept and sent to the engine once the style is
   * there; an error if the style has no such layer */
  private setProperty(group: keyof ChangedProperties, layer: string, name: string, value: Json): void {
    if (this.style && !this.style.layers.some((l) => l.id === layer))
      throw new Error(`isard: no style layer "${layer}" drawn by the vector layer`);

    const changed = this.changed.get(layer) ?? { paint: {}, layout: {} };

    changed[group][name] = value;
    this.changed.set(layer, changed);
    this.changedLayers = undefined;
    if (this.id >= 0 && this.style) {
      const text = JSON.stringify(value);

      if (group === 'paint') this.map.engine.setVectorPaintProperty(this.id, layer, name, text);
      else this.map.engine.setVectorLayoutProperty(this.id, layer, name, text);
    }
    this.restyled?.();
    this.map.requestRender();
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

  /** Whether it shows at all, and whether its fills and lines are drawn by its draped companion instead */
  private sendShown(engine: Engine, id: number): void {
    engine.setVectorLayerShown(id, this.shown, this.draped !== undefined);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addVectorTiles();

    // Draped or not before its style: its tiles cut with their fills and lines or without
    this.sendShown(engine, id);
    this.sendStyle(engine, id);
    engine.setFacades(id, this.facades);
    // A raster created before (on a new engine, the map relinks once every layer is there)
    sendDrape(engine, id, this.drape);
    // An engine made anew (after a device loss) numbers its tiles anew: the tasks in flight aborted, their answers
    // would be taken for other tiles
    this.loading?.abortAll();
    this.sendLoading(engine, id);

    return id;
  }
  /** @internal On a new engine, the raster may come after the layer: draped once both are there */
  override relink(engine: Engine): void {
    sendDrape(engine, this.id, this.drape);
  }
}
