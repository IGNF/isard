/** Raster tiles (basemaps, overlays) as a layer */

import type { Drape, LayerHost, RasterOptions, RasterStyle } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { Layer } from './layers.ts';

/** Raster tiles (basemaps, overlays) */
export class RasterLayer extends Layer {
  /** @internal */
  constructor(
    map: LayerHost,
    private readonly options: Required<
      Omit<RasterOptions, 'size' | 'loader' | 'grid' | 'attribution' | 'before' | 'ramp' | 'crs'>
    > & {
      size: number | undefined;
      loader: RasterOptions['loader'] | undefined;
    },
  ) {
    super(map);
  }

  /** Changes the opacity or saturation, the other kept */
  setStyle(style: Partial<RasterStyle>): void {
    this.options.opacity = style.opacity ?? this.options.opacity;
    this.options.saturation = style.saturation ?? this.options.saturation;
    this.map.engine.setRasterStyle(this.id, this.options.opacity, this.options.saturation);
    this.map.requestRender();
  }

  /** @internal */
  protected create(engine: Engine): number {
    const { url, minZoom, maxZoom, opacity, saturation, size, loader, ground } = this.options;

    return engine.addRaster(url, minZoom, maxZoom, opacity, saturation, size, loader, ground);
  }
}

/** @internal Sends the raster draped on 3D layer `id` (3D Tiles, extrusions): none until its raster is on the map */
export const sendDrape = (engine: Engine, id: number, drape: Drape | undefined): void => {
  const { raster, faces = 'up', opacity = 1 } = drape ?? {};

  engine.setDrape(id, raster && raster.id >= 0 ? raster.id : undefined, faces === 'all', opacity);
};
