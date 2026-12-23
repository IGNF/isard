/** The layers of a map's basemap: a raster or vector basemap (its labels kept on top) and the IGN hillshade, under the
 * other layers. */

import type { Layer } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';
import type { BasemapName } from '../types.ts';
import { rasterBasemap } from './basemaps.ts';
import type { RasterLayer } from './raster.api.ts';
import type { SymbolLayer } from './symbols.api.ts';
import { VECTOR_BASEMAPS, VectorTiles } from './vectortiles.ts';

const isVector = (name: BasemapName): name is keyof typeof VECTOR_BASEMAPS => Object.hasOwn(VECTOR_BASEMAPS, name);

/** The basemap and the hillshade of a map, replaced together */
export class BasemapLayers {
  private readonly map: GeoMap;
  /** URL of the vector basemaps' workers */
  private readonly workerUrl: string | URL;
  private basemap: Layer | undefined;
  private hillshade: RasterLayer | undefined;
  /** The vector basemap, if any: its tiles' workers and its labels */
  private vector: { tiles: VectorTiles; labels: SymbolLayer } | undefined;

  constructor(map: GeoMap, workerUrl: string | URL) {
    this.map = map;
    this.workerUrl = workerUrl;
  }

  /** Removes the basemap and the hillshade, then adds the basemap `name` (none for 'none') */
  replace(name: BasemapName): void {
    const { map } = this;

    if (this.basemap && map.hasLayer(this.basemap)) this.basemap.remove();
    if (this.hillshade && map.hasLayer(this.hillshade)) this.hillshade.remove();
    // Its raster and labels go with it
    this.destroy();
    this.vector = undefined;

    if (isVector(name)) {
      const tiles = new VectorTiles(map, {
        style: VECTOR_BASEMAPS[name],
        ...(this.workerUrl ? { workerUrl: this.workerUrl } : {}),
        // A backdrop, as the image of the style it was: its buildings flat in their color
        flatBuildings: true,
      });

      // No street glowing at night: the basemap is lit as the ground is
      const vectors = tiles.vectors({ streets: () => false });

      // A backdrop: the picking answers the application's layers, not the basemap's streets
      vectors.setPickable(false);
      this.basemap = vectors;
      this.vector = { tiles, labels: tiles.labels() };
    } else {
      const raster = rasterBasemap(name);

      this.basemap = raster && map.addRaster(raster);
    }
  }

  /** Adds the hillshade at `opacity` (0: none), then puts it and the basemap under all the other layers */
  addHillshade(opacity: number): void {
    const hillshade = rasterBasemap('hillshade');

    this.hillshade = opacity > 0 && hillshade ? this.map.addRaster({ ...hillshade, opacity }) : undefined;
    if (this.hillshade) this.map.moveLayerToBottom(this.hillshade);
    if (this.basemap) this.map.moveLayerToBottom(this.basemap);
  }

  /** Stops the vector basemap's tiles (their layers removed) */
  destroy(): void {
    this.vector?.tiles.remove();
  }
}
