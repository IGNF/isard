/** GeoPackages: their contents, CRSs, tile grids, tiles and features, read in place from a file Bun's SQLite made */
import { Database } from 'bun:sqlite';
import { describe, expect, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { geoPackageOf } from '../../src/cartography/geopackage.ts';
import { SqliteFile } from '../../src/data/sqlite.ts';
import { parseGeoPackageGeometry, parseWkb } from '../../src/data/wkb.ts';

/** WKB of a point (little-endian), with a height if given */
const point = (x: number, y: number, z?: number) => {
  const bytes = new DataView(new ArrayBuffer(z === undefined ? 21 : 29));

  bytes.setUint8(0, 1);
  bytes.setUint32(1, z === undefined ? 1 : 1001, true);
  bytes.setFloat64(5, x, true);
  bytes.setFloat64(13, y, true);
  if (z !== undefined) bytes.setFloat64(21, z, true);

  return new Uint8Array(bytes.buffer);
};

/** WKB of a polygon of one ring, big-endian */
const polygon = (ring: [number, number][]) => {
  const bytes = new DataView(new ArrayBuffer(13 + 16 * ring.length));

  bytes.setUint8(0, 0);
  bytes.setUint32(1, 3);
  bytes.setUint32(5, 1);
  bytes.setUint32(9, ring.length);
  ring.forEach(([x, y], i) => {
    bytes.setFloat64(13 + 16 * i, x);
    bytes.setFloat64(21 + 16 * i, y);
  });

  return new Uint8Array(bytes.buffer);
};

/** A GeoPackage geometry: its `GP` header (an envelope of 32 bytes), its SRS id, then its WKB */
const gp = (wkb: Uint8Array, srsId: number) => {
  const head = new DataView(new ArrayBuffer(8 + 32));

  head.setUint8(0, 0x47);
  head.setUint8(1, 0x50);
  head.setUint8(3, 0b0000_0011);
  head.setInt32(4, srsId, true);

  return new Uint8Array([...new Uint8Array(head.buffer), ...wkb]);
};

/** A GeoPackage of a tile table in Lambert-93 (two levels) and a feature table, read from its bytes */
const made = () => {
  const dir = mkdtempSync(join(tmpdir(), 'isard-gpkg-'));
  const path = join(dir, 'test.gpkg');
  const db = new Database(path);

  db.run(
    'CREATE TABLE gpkg_spatial_ref_sys (srs_name TEXT, srs_id INTEGER PRIMARY KEY, organization TEXT, organization_coordsys_id INTEGER, definition TEXT, description TEXT)',
  );
  db.run(
    "INSERT INTO gpkg_spatial_ref_sys VALUES ('WGS 84', 4326, 'EPSG', 4326, 'undefined', ''), ('RGF93 / Lambert-93', 2154, 'EPSG', 2154, 'undefined', '')",
  );
  db.run(
    'CREATE TABLE gpkg_contents (table_name TEXT PRIMARY KEY, data_type TEXT, identifier TEXT, description TEXT, srs_id INTEGER)',
  );
  db.run(
    "INSERT INTO gpkg_contents VALUES ('ortho', 'tiles', 'Ortho', '', 2154), ('sites', 'features', 'Sites', 'Some sites', 2154)",
  );
  db.run(
    'CREATE TABLE gpkg_tile_matrix_set (table_name TEXT PRIMARY KEY, srs_id INTEGER, min_x REAL, min_y REAL, max_x REAL, max_y REAL)',
  );
  db.run("INSERT INTO gpkg_tile_matrix_set VALUES ('ortho', 2154, 640000, 6850000, 665600, 6875600)");
  db.run(
    'CREATE TABLE gpkg_tile_matrix (table_name TEXT, zoom_level INTEGER, matrix_width INTEGER, matrix_height INTEGER, tile_width INTEGER, tile_height INTEGER, pixel_x_size REAL, pixel_y_size REAL, PRIMARY KEY (table_name, zoom_level))',
  );
  db.run(
    "INSERT INTO gpkg_tile_matrix VALUES ('ortho', 0, 1, 1, 256, 256, 100, 100), ('ortho', 1, 2, 2, 256, 256, 50, 50)",
  );
  db.run(
    'CREATE TABLE ortho (id INTEGER PRIMARY KEY AUTOINCREMENT, zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB, UNIQUE (zoom_level, tile_column, tile_row))',
  );
  db.run('INSERT INTO ortho (zoom_level, tile_column, tile_row, tile_data) VALUES (1, 1, 0, ?)', [
    new Uint8Array([4, 2]),
  ]);
  db.run(
    'CREATE TABLE gpkg_geometry_columns (table_name TEXT, column_name TEXT, geometry_type_name TEXT, srs_id INTEGER, z INTEGER, m INTEGER)',
  );
  db.run("INSERT INTO gpkg_geometry_columns VALUES ('sites', 'shape', 'GEOMETRY', 2154, 1, 0)");
  db.run('CREATE TABLE sites (fid INTEGER PRIMARY KEY AUTOINCREMENT, shape BLOB, name TEXT, height REAL)');
  db.run("INSERT INTO sites (shape, name, height) VALUES (?, 'Panthéon', 83)", [
    gp(point(652011.8817, 6860882.5655, 35), 2154),
  ]);
  db.run("INSERT INTO sites (shape, name, height) VALUES (?, 'Square', NULL)", [
    gp(
      polygon([
        [652000, 6860000],
        [653000, 6860000],
        [653000, 6861000],
        [652000, 6860000],
      ]),
      2154,
    ),
  ]);
  db.close();

  const bytes = readFileSync(path);

  rmSync(dir, { recursive: true });

  return geoPackageOf(
    new SqliteFile(async (offset, length) => new Uint8Array(bytes.subarray(offset, offset + length))),
  );
};

describe('GeoPackage', () => {
  test('its contents; a tile table grid in its CRS, its tiles by level and position', async () => {
    const file = made();

    expect((await file.contents()).map((c) => [c.table, c.dataType, c.srsId])).toEqual([
      ['ortho', 'tiles', 2154],
      ['sites', 'features', 2154],
    ]);

    const { grid, crs } = await file.grid('ortho');

    expect(crs).toBe('EPSG:2154');
    expect(grid.matrices).toEqual([
      expect.objectContaining({ id: '0', resolution: 100, origin: [640000, 6875600], tileWidth: 256, matrixWidth: 1 }),
      expect.objectContaining({ id: '1', resolution: 50, resolutionY: 50, matrixHeight: 2 }),
    ]);
    expect(await file.tile('ortho', 1, 1, 0)).toEqual(new Uint8Array([4, 2]));
    expect(await file.tile('ortho', 1, 0, 0)).toBeUndefined();
  });

  test('a feature table as GeoJSON in longitudes and latitudes, its other columns its properties', async () => {
    const { features } = await made().features('sites');
    const [pantheon, square] = features;

    expect(pantheon?.properties).toEqual({ fid: 1, name: 'Panthéon', height: 83 });
    expect(pantheon?.geometry?.type).toBe('Point');

    const [lon = 0, lat = 0, z] = pantheon?.geometry?.type === 'Point' ? pantheon.geometry.coordinates : [];

    // Lambert-93 back to degrees (PROJ: 2.3461, 48.8462), the height kept
    expect(lon).toBeCloseTo(2.3461, 4);
    expect(lat).toBeCloseTo(48.8462, 4);
    expect(z).toBe(35);
    expect(square?.geometry?.type).toBe('Polygon');
  });

  test('WKB of either byte order, its Z and M, multis and collections; GeoPackage headers', () => {
    expect(parseWkb(point(1, 2))).toEqual({ type: 'Point', coordinates: [1, 2] });
    expect(
      parseWkb(
        polygon([
          [0, 0],
          [1, 0],
          [0, 1],
          [0, 0],
        ]),
      ),
    ).toEqual({
      type: 'Polygon',
      coordinates: [
        [
          [0, 0],
          [1, 0],
          [0, 1],
          [0, 0],
        ],
      ],
    });

    // A MultiPoint of two points with M (2004): M left out
    const multi = new DataView(new ArrayBuffer(9 + 2 * 29));

    multi.setUint8(0, 1);
    multi.setUint32(1, 2004, true);
    multi.setUint32(5, 2, true);
    [0, 1].forEach((i) => {
      const at = 9 + 29 * i;

      multi.setUint8(at, 1);
      multi.setUint32(at + 1, 2001, true);
      multi.setFloat64(at + 5, i, true);
      multi.setFloat64(at + 13, i + 10, true);
      multi.setFloat64(at + 21, 99, true);
    });
    expect(parseWkb(new Uint8Array(multi.buffer))).toEqual({
      type: 'MultiPoint',
      coordinates: [
        [0, 10],
        [1, 11],
      ],
    });
    expect(parseGeoPackageGeometry(gp(point(5, 6), 4326))).toEqual({ type: 'Point', coordinates: [5, 6] });
    expect(parseGeoPackageGeometry(new Uint8Array([1, 2, 3]))).toBeNull();
  });
});
