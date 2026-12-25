/**
 * GeoPackage (#267, OGC 12-128; the DGIWG profile's files): rasters and features carried in one SQLite file, read in
 * place by the archives module (`isard_layers::xyz::archive::geopackage`) by range requests of its URL. Its contents
 * (`gpkg_contents`), each table's CRS (`gpkg_spatial_ref_sys`: an EPSG code built in, else its WKT), a feature table's
 * rows as GeoJSON, put here in longitudes and latitudes. Its tile tables, each in its own grid, have their tiles named
 * `gpkg://<file>/<table>/{z}/{x}/{y}`: `map.addGeoPackage` adds them as raster layers the engine reprojects.
 */

import type { FeatureCollection, Properties } from '../data/features.ts';
import { geometriesOf } from '../data/mixed-geometries.ts';
import { projectedCrs } from '../data/reproject.ts';
import { vectorTilesModule } from '../decoding/basemap/module.ts';
import { vectorTilesUrl } from '../engine-loader.ts';
import { type CrsLike, getCrs, inverseMany } from '../geodesy/geodesy.api.ts';
import { prepareGeodesy } from '../geodesy/module.ts';
import { crsOfWkt } from '../geodesy/wkt.ts';
import type { GeoMap } from '../map.ts';
import type { TileMatrix } from '../services/services.api.ts';
import type { GeoPackageOptions } from '../types.api.ts';
import { geoPackageContents, geoPackageFeatures, geoPackageSrs, geoPackageTiles } from '../wasm/isard_archives.js';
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

/** The GeoPackage of a URL (a `blob:` URL of a file dropped on the page: read whole) */
export const openGeoPackage = (url: string): GeoPackage => {
  const file = absoluteUrl(url);
  const name = `gpkg://${file}`;
  // Its CRSs' definitions read by the geodesy modules: compiled while its pages download
  void prepareGeodesy();

  /** A call of the archives module, beside the package before any map is made */
  const ask = <T>(call: () => Promise<T>): Promise<T> =>
    withArchives(file, call, vectorTilesModule.url ?? vectorTilesUrl({}));

  return {
    contents: async () => {
      const contents: (Omit<GeoPackageContent, 'srsId'> & { srsId: number | null })[] = JSON.parse(
        await ask(() => geoPackageContents(name)),
      );

      return contents.map((content) => ({ ...content, srsId: content.srsId ?? Number.NaN }));
    },
    crs: async (srsId) => {
      const srs: Srs | null = JSON.parse(await ask(() => geoPackageSrs(name, srsId)));

      if (!srs) throw new Error(`isard: GeoPackage SRS ${srsId}: not in the file`);

      return crsOfSrs(srs);
    },
    features: async (table) => {
      const read = await ask(() => geoPackageFeatures(name, table));
      const srs: Srs | null = JSON.parse(read.srs);
      const crs = projectedCrs(srs ? crsOfSrs(srs) : undefined);

      if (crs) inverseMany(crs, read.positions);

      const properties: Properties[] = JSON.parse(read.properties);
      const geometry = geometriesOf(read);

      return {
        type: 'FeatureCollection',
        features: properties.map((each) => ({ type: 'Feature', geometry: geometry(), properties: each })),
      };
    },
  };
};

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
