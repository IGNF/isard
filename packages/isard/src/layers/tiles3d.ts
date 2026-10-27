/** A 3D Tiles tileset as a layer: its style, its features picked */

import { rgb } from '../settings.ts';
import type { LayerHost, Tiles3dStyle } from '../types.ts';
import type { Engine, Tiles3dStats } from '../wasm/isard.js';
import type { Feature } from './features.ts';
import { Layer } from './layers.ts';

/** Textured meshes in 3D Tiles */
export class Tiles3dLayer extends Layer {
  /** @internal */
  constructor(
    map: LayerHost,
    private readonly url: string,
    private readonly geoid: boolean,
    private style: Tiles3dStyle,
    private facades = false,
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

  setStyle(style: Partial<Tiles3dStyle>): void {
    this.style = { ...this.style, ...style };
    // Kept for its creation while the engine with 3D Tiles loads
    if (this.id < 0) return;
    this.applyStyle(this.map.engine, this.id);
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
    const id = engine.addTiles3d(this.url, this.style.maxScreenSpaceError, this.geoid);

    this.applyStyle(engine, id);
    engine.setTiles3dFacades(id, this.facades);

    return id;
  }

  private applyStyle(engine: Engine, id: number): void {
    const { maxScreenSpaceError, opacity, pointSize, color } = this.style;

    engine.setTiles3dStyle(id, maxScreenSpaceError, opacity, pointSize, new Float32Array(color ? rgb(color) : []));
  }
}
