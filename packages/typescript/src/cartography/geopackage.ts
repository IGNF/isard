/**
 * GeoPackage (#267, OGC 12-128; the DGIWG profile's files): rasters and features carried in one SQLite file, read in
 * place (`data/sqlite.ts`) by range requests of its URL. Its contents (`gpkg_contents`), each table's CRS
 * (`gpkg_spatial_ref_sys`: an EPSG code built in, else its WKT), a feature table's rows as GeoJSON in longitudes and
 * latitudes (its geometry column's blobs: a `GP` header then WKB). Its tile tables, each in its own grid, are read by
 * the archives module (`isard_layers::xyz::archive::geopackage`), their tiles named
 * `gpkg://<file>/<table>/{z}/{x}/{y}`: `map.addGeoPackage` adds them as raster layers the engine reprojects.
 */

import type { Feature, FeatureCollection, Properties } from '../data/features.ts';
import { reproject } from '../data/reproject.ts';
import { SqliteFile, type SqlValue } from '../data/sqlite.ts';
import { parseGeoPackageGeometry } from '../data/wkb.ts';
import { type CrsLike, getCrs } from '../geodesy/geodesy.api.ts';
import { prepareGeodesy } from '../geodesy/module.ts';
import { crsOfWkt } from '../geodesy/wkt.ts';
import type { GeoMap } from '../map.ts';
import type { TileMatrix } from '../services/services.api.ts';
import type { GeoPackageOptions } from '../types.api.ts';
import { geoPackageTiles } from '../wasm/isard_archives.js';
import { absoluteUrl, withArchives } from './archives.ts';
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
  /** A feature table's rows as GeoJSON features in longitudes and latitudes, their other columns their properties */
  features(table: string): Promise<FeatureCollection<Properties>>;
}

const text = (value: SqlValue | undefined): string => (typeof value === 'string' ? value : '');
const number = (value: SqlValue | undefined): number => (typeof value === 'number' ? value : Number.NaN);

/** A CRS of a GeoPackage, as `gpkg_spatial_ref_sys` holds it */
interface Srs {
  id: number;
  organization: string;
  code: number;
  /** Its WKT */
  definition: string;
}

/** The CRS of a GeoPackage's SRS: its EPSG code when built in, else read from its WKT */
const crsOfSrs = ({ id, organization, code, definition }: Srs): CrsLike => {
  const named = organization.toUpperCase() === 'EPSG' && Number.isFinite(code) ? `EPSG:${code}` : undefined;

  if (named) {
    try {
      getCrs(named);

      return named;
    } catch {
      // Not built in: its WKT
    }
  }

  const fromWkt = crsOfWkt(definition);

  if (fromWkt) return fromWkt;

  throw new Error(`isard: GeoPackage SRS ${id}: no CRS known for it`);
};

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

    return crsOfSrs({
      id: srsId,
      organization: text(srs?.organization),
      code: number(srs?.organization_coordsys_id),
      definition: text(srs?.definition),
    });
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

/** The GeoPackage of a URL (a `blob:` URL of a file dropped on the page: read whole) */
export const openGeoPackage = (url: string): GeoPackage => geoPackageOf(SqliteFile.fromUrl(url));

/** A tile table of a GeoPackage, as the archives module reads it (`geoPackageTiles`) */
interface TileTable {
  table: string;
  srs: Srs;
  matrices: TileMatrix[];
}

/** @internal `GeoMap.addGeoPackage`: its tile tables as raster layers, reprojected by the engine from their grids */
export const geoPackageLayers = async (
  map: Pick<GeoMap, 'addRaster'>,
  options: GeoPackageOptions,
): Promise<RasterLayer[]> => {
  const url = absoluteUrl(options.url);
  // Its CRSs' definitions read by the geodesy modules: compiled while its pages download
  const [json] = await Promise.all([withArchives(url, () => geoPackageTiles(`gpkg://${url}`)), prepareGeodesy()]);
  const found: TileTable[] = JSON.parse(json);
  const tables = options.tables
    ? options.tables.map((name) => {
        const table = found.find((t) => t.table === name);

        if (!table) throw new Error(`isard: GeoPackage: no tile table ${name}`);

        return table;
      })
    : found;

  return tables.map(({ table, srs, matrices }) =>
    map.addRaster({
      url: `gpkg://${url}/${encodeURIComponent(table)}/{z}/{x}/{y}`,
      // Its CRS given as `crs`: one of the file's own (its WKT) is not a name
      grid: { crs: `GPKG:${srs.id}`, matrices },
      crs: crsOfSrs(srs),
      ...(options.opacity === undefined ? {} : { opacity: options.opacity }),
      ...(options.attribution ? { attribution: options.attribution } : {}),
      ...(options.before ? { before: options.before } : {}),
    }),
  );
};
