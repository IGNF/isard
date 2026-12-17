/**
 * GeoPackage (#267, OGC 12-128; the DGIWG profile's files): rasters and features carried in one SQLite file, read in
 * place (`data/sqlite.ts`) by range requests of its URL. Its contents (`gpkg_contents`), each table's CRS
 * (`gpkg_spatial_ref_sys`: an EPSG code built in, else its WKT), a tile table's grid (`gpkg_tile_matrix_set`,
 * `gpkg_tile_matrix`) for the map to reproject into Web Mercator as a WMTS's, its tiles by level and position (rows from
 * the north), a feature table's rows as GeoJSON in longitudes and latitudes (its geometry column's blobs: a `GP` header
 * then WKB). Its tiles are named `gpkg://<file>/<table>/{z}/{x}/{y}` for the workers (`cartography/geopackage-tiles.ts`).
 */

import type { Feature, FeatureCollection, Properties } from '../data/features.ts';
import { reproject } from '../data/reproject.ts';
import type { SqliteFile, SqlValue } from '../data/sqlite.ts';
import { parseGeoPackageGeometry } from '../data/wkb.ts';
import { type CrsLike, getCrs } from '../geodesy/geodesy.api.ts';
import { prepareGeodesy } from '../geodesy/module.ts';
import { crsOfWkt } from '../geodesy/wkt.ts';
import type { Layer } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';
import type { TileMatrix, TileMatrixSet } from '../services/services.api.ts';
import { geoPackageFile, geoPackageTileOf } from './geopackage-tiles.ts';
import type { RasterLayer } from './raster.api.ts';

/** A table of the file, as `gpkg_contents` lists it */
export interface GeoPackageContent {
  table: string;
  /** `'tiles'`, `'features'`, `'2d-gridded-coverage'` (elevations) or another extension's */
  dataType: string;
  identifier: string;
  description: string;
  srsId: number;
}

/** A GeoPackage read in place */
export interface GeoPackage {
  /** Its tables, as `gpkg_contents` lists them */
  contents(): Promise<GeoPackageContent[]>;
  /** The CRS of an SRS id of the file */
  crs(srsId: number): Promise<CrsLike>;
  /** A tile table's grid and its CRS: the map reprojects it (`addRaster({ url, grid, crs })`) */
  grid(table: string): Promise<{ grid: TileMatrixSet; crs: CrsLike }>;
  /** A tile's bytes by its level and position (rows from the north), undefined where there is none */
  tile(table: string, z: number, x: number, y: number): Promise<Uint8Array<ArrayBuffer> | undefined>;
  /** A feature table's rows as GeoJSON features in longitudes and latitudes, their other columns their properties */
  features(table: string): Promise<FeatureCollection<Properties>>;
}

const text = (value: SqlValue | undefined): string => (typeof value === 'string' ? value : '');
const number = (value: SqlValue | undefined): number => (typeof value === 'number' ? value : Number.NaN);

/** A GeoPackage of a `SqliteFile` */
export const geoPackageOf = (file: SqliteFile): GeoPackage => {
  // Its CRSs' definitions read by the geodesy modules: compiled while its pages download
  void prepareGeodesy();

  const all = async <T>(table: string, map: (row: Record<string, SqlValue>) => T): Promise<T[]> => {
    const out: T[] = [];

    for await (const row of file.records(table)) out.push(map(row));

    return out;
  };
  const crs = async (srsId: number): Promise<CrsLike> => {
    const srs = await file.first('gpkg_spatial_ref_sys', ['srs_id'], [srsId]);
    const code = number(srs?.organization_coordsys_id);
    const named =
      text(srs?.organization).toUpperCase() === 'EPSG' && Number.isFinite(code) ? `EPSG:${code}` : undefined;

    if (named) {
      try {
        getCrs(named);

        return named;
      } catch {
        // Not built in: its WKT
      }
    }

    const fromWkt = crsOfWkt(text(srs?.definition));

    if (fromWkt) return fromWkt;

    throw new Error(`isard: GeoPackage SRS ${srsId}: no CRS known for it`);
  };

  return {
    contents: () =>
      all('gpkg_contents', (row) => ({
        table: text(row.table_name),
        dataType: text(row.data_type),
        identifier: text(row.identifier),
        description: text(row.description),
        srsId: number(row.srs_id),
      })),
    crs,
    grid: async (table) => {
      const set = await file.first('gpkg_tile_matrix_set', ['table_name'], [table]);

      if (!set) throw new Error(`isard: GeoPackage: no tile table ${table}`);

      const origin: [number, number] = [number(set.min_x), number(set.max_y)];
      const matrices = (await all('gpkg_tile_matrix', (row) => row))
        .filter((row) => text(row.table_name) === table)
        .map(
          (row): TileMatrix => ({
            id: String(number(row.zoom_level)),
            resolution: number(row.pixel_x_size),
            resolutionY: number(row.pixel_y_size),
            origin,
            tileWidth: number(row.tile_width),
            tileHeight: number(row.tile_height),
            matrixWidth: number(row.matrix_width),
            matrixHeight: number(row.matrix_height),
          }),
        );

      const srsId = number(set.srs_id);

      // Its CRS given as `crs`: one of the file's own (its WKT) is not a name
      return { grid: { crs: `GPKG:${srsId}`, matrices }, crs: await crs(srsId) };
    },
    tile: (table, z, x, y) => geoPackageTileOf(file, table, z, x, y),
    features: async (table) => {
      const [column, content] = await Promise.all([
        file.first('gpkg_geometry_columns', ['table_name'], [table]),
        file.first('gpkg_contents', ['table_name'], [table]),
      ]);
      const geometry = text(column?.column_name).toLowerCase() || 'geom';
      const features = await all(table, (row): Feature<Properties> => {
        const blob = row[geometry];
        const properties = Object.fromEntries(
          Object.entries(row).filter(([key, value]) => key !== geometry && !(value instanceof Uint8Array)),
        );

        return {
          type: 'Feature',
          geometry: blob instanceof Uint8Array ? parseGeoPackageGeometry(blob) : null,
          properties,
        };
      });
      const collection: FeatureCollection<Properties> = { type: 'FeatureCollection', features };
      const srsId = number(column?.srs_id ?? content?.srs_id);
      const from = Number.isFinite(srsId) ? await crs(srsId) : 'EPSG:4326';

      return from === 'EPSG:4326' ? collection : reproject(collection, from);
    },
  };
};

/** The GeoPackage of a URL (a `blob:` URL of a file dropped on the page: read whole), its pages shared with the
 * workers' reads of the same page */
export const openGeoPackage = (url: string): GeoPackage => geoPackageOf(geoPackageFile(url));

/** Options of `GeoMap.addGeoPackage` */
export interface GeoPackageOptions {
  /** The file's URL (a `blob:` URL of a file dropped on the page) */
  url: string;
  /** Its tile tables drawn, in this order (default all of them, as `gpkg_contents` lists them) */
  tables?: string[];
  opacity?: number;
  /** Credits, HTML */
  attribution?: string;
  /** Under this layer */
  before?: Layer;
}

/** The URL of the page (or of the worker), to make a relative URL absolute: the workers read the file too */
const absolute = (url: string): string => {
  const location: unknown = Reflect.get(globalThis, 'location');
  const base = typeof location === 'object' && location !== null ? Reflect.get(location, 'href') : undefined;

  try {
    return typeof base === 'string' ? new URL(url, base).href : url;
  } catch {
    return url;
  }
};

/** @internal `GeoMap.addGeoPackage`: its tile tables as raster layers, reprojected from their grids */
export const geoPackageLayers = async (
  map: Pick<GeoMap, 'addRaster'>,
  options: GeoPackageOptions,
): Promise<RasterLayer[]> => {
  const url = absolute(options.url);
  const file = openGeoPackage(url);
  const tiles = (await file.contents()).filter((c) => c.dataType === 'tiles').map((c) => c.table);
  const tables = options.tables ?? tiles;

  return Promise.all(
    tables.map(async (table) =>
      map.addRaster({
        url: `gpkg://${url}/${encodeURIComponent(table)}/{z}/{x}/{y}`,
        ...(await file.grid(table)),
        ...(options.opacity === undefined ? {} : { opacity: options.opacity }),
        ...(options.attribution ? { attribution: options.attribution } : {}),
        ...(options.before ? { before: options.before } : {}),
      }),
    ),
  );
};
