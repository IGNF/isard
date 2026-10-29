/** A 3D Tiles tileset as a layer: its style, its features picked */

import type { Engine } from '../engine-type.ts';
import { rgb } from '../settings.ts';
import type { FeatureColor, LayerHost, Tiles3dDrape, Tiles3dStyle } from '../types.ts';
import { parseColor } from '../util/color.ts';
import type { Tiles3dStats } from '../wasm/isard.js';
import type { Feature } from './features.ts';
import { Layer } from './layers.ts';

/**
 * The engine's colors of a tile's features from a `featureColor`: RGBA bytes for each (alpha 0: the layer's color),
 * the CSS colors parsed once each
 */
const featureColors = (color: FeatureColor) => {
  const parsed = new Map<string, number[]>();
  const bytesOf = (css: string) => {
    const known = parsed.get(css);

    if (known) return known;

    const [r, g, b] = parseColor(css);
    const made = [r, g, b].map((c) => Math.round(c * 255)).concat(255);

    parsed.set(css, made);

    return made;
  };

  return (properties: Record<string, unknown>[] | undefined, count: number): Uint8Array => {
    const rgba = new Uint8Array(count * 4);

    Array.from({ length: count }, (_, i) => color(properties?.[i] ?? {}, i)).forEach((css, i) => {
      if (css) rgba.set(bytesOf(css), i * 4);
    });

    return rgba;
  };
};

/** Textured meshes in 3D Tiles */
export class Tiles3dLayer extends Layer {
  /** @internal */
  constructor(
    map: LayerHost,
    private readonly url: string,
    private readonly geoid: boolean,
    private style: Tiles3dStyle,
    private facades = false,
    private drape: Tiles3dDrape | undefined = undefined,
  ) {
    super(map);
  }

  /** Whether the walls of its untextured meshes (buildings without their photos, as the IGN's Bâtiments 3D) show
   * windows, as the vector tiles' buildings do: glass by day, some lit at night. Their faces near vertical are walls,
   * bays of 3 metres along them and floors of 3.2 metres from the ellipsoid (a mesh tells neither foot nor top) */
  setFacades(facades: boolean): void {
    this.facades = facades;
    // Kept for its creation while the engine with 3D Tiles loads
    if (this.id < 0) return;
    this.map.engine.setTiles3dFacades(this.id, facades);
    this.map.requestRender();
  }

  /** A raster layer draped on its meshes, its roofs by default (see `Tiles3dDrape`); undefined: none */
  setDrape(drape: Tiles3dDrape | undefined): void {
    this.drape = drape;
    // Kept for its creation while the engine with 3D Tiles loads
    if (this.id < 0) return;
    this.sendDrape(this.map.engine, this.id);
    this.map.requestRender();
  }

  setStyle(style: Partial<Tiles3dStyle>): void {
    this.style = { ...this.style, ...style };
    // Kept for its creation while the engine with 3D Tiles loads
    if (this.id < 0) return;
    this.applyStyle(this.map.engine, this.id);
    // The features colored again only when their function changed: every tile asks for its colors then
    if ('featureColor' in style) this.applyFeatureColor(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** @internal */
  override get needsFullEngine(): boolean {
    return true;
  }

  /** @internal The feature picked (`pickFeature`, 'hoverfeature'): the properties of its feature in the tile
   * (`EXT_structural_metadata`, a b3dm batch table), none for a mesh without features; its index in the tile as id */
  featureAt(index: number): Feature<Record<string, unknown>> | undefined {
    if (this.id < 0) return undefined;

    const hit = this.map.engine.tiles3dFeature(this.id, index);

    if (!hit) return undefined;

    const [properties, feature] = hit;

    return { type: 'Feature', id: feature, properties: properties ?? {}, geometry: null };
  }

  /** Loading counters; undefined once the layer is removed, and while the engine with 3D Tiles loads (see
   * `GeoMapOptions.tiles3d`) */
  stats(): Tiles3dStats | undefined {
    return this.id < 0 ? undefined : this.map.engine.tiles3dStats(this.id);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addTiles3d(this.url, this.style.maxScreenSpaceError * this.map.quality.errorScale, this.geoid);

    this.applyStyle(engine, id);
    this.applyFeatureColor(engine, id);
    engine.setTiles3dFacades(id, this.facades);
    // A raster created before (on a new engine, the map relinks once every layer is there)
    this.sendDrape(engine, id);

    return id;
  }

  /** @internal On a new engine, the raster may come after the tiles: draped once both are there */
  override relink(engine: Engine): void {
    this.sendDrape(engine, this.id);
  }

  private sendDrape(engine: Engine, id: number): void {
    const { raster, faces = 'up', opacity = 1 } = this.drape ?? {};
    const rasterId = raster && raster.id >= 0 ? raster.id : undefined;

    engine.setTiles3dDrape(id, rasterId, faces === 'all', opacity);
  }

  /** @internal */
  override qualityChanged(): void {
    if (this.id >= 0) this.applyStyle(this.map.engine, this.id);
  }

  private applyStyle(engine: Engine, id: number): void {
    const { maxScreenSpaceError, opacity, pointSize, color } = this.style;
    // Coarser far away at a lower quality
    const error = maxScreenSpaceError * this.map.quality.errorScale;

    engine.setTiles3dStyle(id, error, opacity, pointSize, new Float32Array(color ? rgb(color) : []));
  }

  private applyFeatureColor(engine: Engine, id: number): void {
    const { featureColor } = this.style;

    engine.setTiles3dFeatureColors(id, featureColor ? featureColors(featureColor) : null);
  }
}
