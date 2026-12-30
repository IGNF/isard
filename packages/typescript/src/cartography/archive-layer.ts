/** The files of tiles the map adds whole (`map.addPmtiles`, `map.addMbtiles`) and the plain style of vector tiles
 * (`basicStyle`), both made by the archives module (`isard-layers`' `xyz::archive::layer`, `vector_tiles::basic_style`)
 * on the page */

import type { RasterLayer } from '../generated/cartography/raster.ts';
import type { ArchiveOptions } from '../generated/types.ts';
import { basicStyle as basicStyleOf, archiveLayer as layerOfArchive } from '../generated/wasm/isard_archives.js';
import type { GeoMap } from '../map.ts';
import { isStyle, type Style } from '../style/style.ts';
import { archiveUrl, withArchives } from './archives.ts';
import type { VectorTiles } from './vectortiles.ts';

/** A style made by the archives module, checked */
const styleOf = (json: string): Style => {
  const style: unknown = JSON.parse(json);

  if (!isStyle(style)) throw new Error('isard: the archives module made a style that is not one');

  return style;
};

/**
 * A plain MapLibre style for vector tiles known only by their layers' names (a PMTiles archive's `vector_layers`, an
 * MBTiles' metadata): each layer's polygons filled, its lines and outlines stroked and its points as circles, a color
 * per layer, the `name` of points as labels. `source` is the style's vector source (`url`: TileJSON or `pmtiles://…`,
 * or `tiles`). Made by the archives module (`isard-layers`' `vector_tiles::basic_style`), loaded first
 */
export const basicStyle = async (
  source: { url?: string; tiles?: string[]; minzoom?: number; maxzoom?: number },
  layers: readonly string[],
): Promise<Style> => {
  const where = source.url ?? source.tiles?.[0] ?? 'a basic style';

  return styleOf(await withArchives(where, async () => basicStyleOf(JSON.stringify(source), [...layers])));
};

/** @internal `map.addPmtiles`, `map.addMbtiles`: the file at `options.url` (with `scheme` or not) as the archives
 * module describes it (`archiveLayer`): a raster layer of its images, or vector tiles with their vector layer and
 * labels */
export const archiveLayer = async (
  map: GeoMap,
  options: ArchiveOptions,
  scheme: 'pmtiles://' | 'mbtiles://',
): Promise<RasterLayer | VectorTiles> => {
  const { url, opacity, size, before } = options;
  const file = archiveUrl(url.startsWith(scheme) ? url : `${scheme}${url}`) ?? url;
  const layer = await withArchives(file, () => layerOfArchive(file));
  const attribution = options.attribution ?? layer.attribution;
  const kind = options.kind ?? (layer.vector ? 'vector' : 'raster');

  if (kind === 'raster')
    return map.addRaster({
      url: file,
      minZoom: layer.minZoom,
      maxZoom: layer.maxZoom,
      ...(opacity === undefined ? {} : { opacity }),
      ...(size === undefined ? {} : { size }),
      ...(before ? { before } : {}),
      ...(attribution ? { attribution } : {}),
    });

  const style = options.style ?? styleOf(layer.style);
  const tiles = map.vectorTiles({ style, ...(attribution ? { attribution } : {}) });

  // A backdrop, as the raster layer of an archive of images: at the archive's opacity as a whole, not picked
  tiles.vectors({ ...(before ? { before } : {}), ...(opacity === undefined ? {} : { opacity }) }).setPickable(false);
  tiles.labels();

  return tiles;
};
