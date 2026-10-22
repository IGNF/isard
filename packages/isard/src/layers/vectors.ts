/**
 * The fills and lines of a MapLibre style drawn as geometry, tile by tile (`VectorTiles.vectors`), instead of into the
 * images of a raster layer: sharp at any zoom and pitch, on the relief, picked by feature, restyled without cutting the
 * tiles again. The workers cut each vector tile into polygons and lines and style its features; the engine draws the
 * style's layers in their order, each over its zoom range.
 */

import type { LayerHost } from '../types.ts';
import type { Engine } from '../wasm/isard.js';
import type { TileMesh, TileVectors } from '../workers/basemap.worker.ts';
import { type Feature, FLOATS } from './features.ts';
import { Layer } from './layers.ts';

/** A style layer as the engine draws it: its kind, zoom range, visibility and dashes (dash, gap, dash, gap, in line
 * widths; zeros: solid) */
export interface VectorSublayer {
  /** The style layer's id */
  id: string;
  /** Its source layer, if any (not for a background) */
  sourceLayer: string | undefined;
  kind: 'fill' | 'line';
  minZoom: number;
  maxZoom: number;
  visible: boolean;
  dash: [number, number, number, number];
}

/** The properties of a picked feature, with the style layer that drew it */
export type VectorFeature = Feature<Record<string, unknown>> & { layer: string; sourceLayer: string | undefined };

interface Tile {
  /** Its number in the engine: tiles are numbered for picking in this order */
  key: number;
  /** Its geometry and styles, kept to give it again to an engine made anew (its mesh is not: sent once) */
  vectors: Omit<TileVectors, 'mesh'>;
}

export class VectorLayer extends Layer {
  private readonly tiles = new Map<string, Tile>();
  private sublayers: VectorSublayer[] = [];
  private nextKey = 0;
  /** The whole layer shown (`setVisible`), over each style layer's visibility */
  private shown = true;
  /** @internal Resolved once the style is loaded and its layers drawn known (set by its `VectorTiles`) */
  styled: Promise<void> = Promise.resolve();
  /** @internal Changes a property of a style layer drawn (set by its `VectorTiles`) */
  restyle: ((layer: string, group: 'paint' | 'layout', name: string, value: unknown) => void) | undefined;

  /** @internal */
  constructor(map: LayerHost) {
    super(map);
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

  /** @internal Adds or replaces a tile, cut by the workers (and made ready for the GPU there, with its mesh) */
  setTile(tile: string, vectors: TileVectors): void {
    const key = this.tiles.get(tile)?.key ?? this.nextKey++;
    const { mesh, ...kept } = vectors;
    const t = { key, vectors: kept };

    this.tiles.set(tile, t);
    this.sendTile(this.map.engine, this.id, t, mesh);
    this.map.requestRender();
  }

  /** @internal New styles of a tile's features, as the workers evaluated them (the same features) */
  setTileStyles(tile: string, styles: Float32Array): void {
    const t = this.tiles.get(tile);

    if (!t || styles.length !== t.vectors.properties.length * FLOATS) return;
    t.vectors = { ...t.vectors, styles };
    this.map.engine.setFeatureStyle(this.id, styles, t.key);
    this.map.requestRender();
  }

  /** @internal */
  removeTile(tile: string): void {
    const t = this.tiles.get(tile);

    if (!t) return;
    this.tiles.delete(tile);
    this.map.engine.removeVectorTile(this.id, t.key);
    this.map.requestRender();
  }

  /** The feature of a picked index (no geometry: the tiles hold it cut), its properties and style layer. Tiles are
   * numbered one after the other, in the order they were first added */
  featureAt(index: number): VectorFeature | undefined {
    const tiles = [...this.tiles.values()].sort((a, b) => a.key - b.key);
    // The number of the first feature of each tile
    const firsts = tiles.map((_, i) => tiles.slice(0, i).reduce((n, t) => n + t.vectors.properties.length, 0));
    const i = tiles.findIndex((t, k) => {
      const first = firsts[k] ?? 0;

      return index >= first && index < first + t.vectors.properties.length;
    });
    const tile = tiles[i];

    if (!tile) return undefined;

    const rest = index - (firsts[i] ?? 0);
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

  setVisible(visible: boolean): void {
    this.shown = visible;
    this.sendSublayers(this.map.engine, this.id);
    this.map.requestRender();
  }

  private sendSublayers(engine: Engine, id: number): void {
    const s = this.sublayers;

    engine.setVectorSublayers(
      id,
      Uint8Array.from(s, (l) => (l.kind === 'line' ? 1 : 0)),
      Float64Array.from(s.flatMap((l) => [l.minZoom, l.maxZoom])),
      Uint8Array.from(s, (l) => (l.visible && this.shown ? 1 : 0)),
      Float32Array.from(s.flatMap((l) => l.dash)),
    );
  }

  /** A tile to the engine: its mesh uploaded as it is, or without one its geometry, which the engine makes ready */
  private sendTile(engine: Engine, id: number, tile: Tile, mesh?: TileMesh): void {
    const { fills, lines, styles, properties } = tile.vectors;

    if (mesh) {
      engine.setVectorTileMesh(
        id,
        tile.key,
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
        mesh.bounds,
        properties.length,
      );
      engine.setFeatureStyle(id, styles, tile.key);

      return;
    }
    engine.setVectorTile(
      id,
      tile.key,
      fills.points,
      fills.ringStart,
      fills.polygonStart,
      fills.feature,
      fills.fillStart,
      lines.points,
      lines.start,
      lines.feature,
      lines.lineStart,
      properties.length,
    );
    engine.setFeatureStyle(id, styles, tile.key);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addVectorTiles();

    this.sendSublayers(engine, id);
    this.tiles.forEach((tile) => {
      this.sendTile(engine, id, tile);
    });

    return id;
  }
}
