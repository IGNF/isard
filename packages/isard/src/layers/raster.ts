/** Raster tiles (basemaps, overlays) as a layer */

import type { Drape, LayerHost, RasterMask, RasterOptions, RasterStyle } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import type { Geometry, Position } from './features.ts';
import { Layer } from './layers.ts';

/** Raster tiles (basemaps, overlays) */
export class RasterLayer extends Layer {
  /** @internal */
  constructor(
    map: LayerHost,
    private readonly options: Required<
      Omit<RasterOptions, 'size' | 'loader' | 'grid' | 'attribution' | 'before' | 'ramp' | 'crs' | 'mask'>
    > & {
      size: number | undefined;
      loader: RasterOptions['loader'] | undefined;
      mask: RasterMask | undefined;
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

  /** Shows the layer within other polygons, or outside them (undefined: everywhere); its tiles load again */
  setMask(mask: RasterMask | undefined): void {
    this.options.mask = mask;
    if (this.id >= 0) sendMask(this.map.engine, this.id, mask);
    this.map.requestRender();
  }

  /** @internal */
  protected create(engine: Engine): number {
    const { url, minZoom, maxZoom, opacity, saturation, size, loader, ground, mask } = this.options;
    const id = engine.addRaster(url, minZoom, maxZoom, opacity, saturation, size, loader, ground);

    if (mask) sendMask(engine, id, mask);

    return id;
  }
}

/** The polygons of a geometry (each its rings: its outline, then its holes), wherever they stand in it */
const polygonsOf = (geometry: Geometry | null): Position[][][] => {
  switch (geometry?.type) {
    case 'Polygon':
      return [geometry.coordinates];
    case 'MultiPolygon':
      return geometry.coordinates;
    case 'GeometryCollection':
      return geometry.geometries.flatMap(polygonsOf);
    default:
      return [];
  }
};

/** The geometries of a mask's polygons, whichever way they are given */
const geometriesOf = (polygons: RasterMask['polygons']): (Geometry | null)[] => {
  if (Array.isArray(polygons)) return polygons.map((f) => f.geometry);
  if (polygons.type === 'FeatureCollection') return polygons.features.map((f) => f.geometry);
  if (polygons.type === 'Feature') return [polygons.geometry];

  return [polygons];
};

/** @internal The rings of a mask's polygons: their points in pairs, the points of each ring, the rings of each
 * polygon */
export const maskRings = ({
  polygons,
}: RasterMask): { coordinates: Float64Array; lengths: Uint32Array; rings: Uint32Array } => {
  const all = geometriesOf(polygons).flatMap(polygonsOf);
  const rings = all.flat();

  return {
    // Longitude and latitude, a third coordinate left out
    coordinates: Float64Array.from(rings.flatMap((ring) => ring.flatMap((p) => p.slice(0, 2)))),
    lengths: Uint32Array.from(rings.map((ring) => ring.length)),
    rings: Uint32Array.from(all.map((polygon) => polygon.length)),
  };
};

const sendMask = (engine: Engine, id: number, mask: RasterMask | undefined): void => {
  const { coordinates, lengths, rings } = mask
    ? maskRings(mask)
    : { coordinates: new Float64Array(), lengths: new Uint32Array(), rings: new Uint32Array() };

  engine.setRasterMask(id, coordinates, lengths, rings, mask?.outside ?? false);
};

/** @internal Sends the raster draped on 3D layer `id` (3D Tiles, extrusions): none until its raster is on the map */
export const sendDrape = (engine: Engine, id: number, drape: Drape | undefined): void => {
  const { raster, faces = 'up', opacity = 1 } = drape ?? {};

  engine.setDrape(id, raster && raster.id >= 0 ? raster.id : undefined, faces === 'all', opacity);
};
