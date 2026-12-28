/**
 * Writes the tile archives' contract fixtures from their reference readers. Never edited by hand: run this again when
 * an archive or a case changes.
 *
 *   bun scripts/test/archives-fixture.ts
 *
 * - `tests/fixtures/pmtiles.json`: PMTiles v3 archives (`tests/fixtures/archives/*.pmtiles`) read by Protomaps'
 *   own reader (the `pmtiles` package): each archive's header and metadata, and the bytes of tiles asked by level and
 *   position (decompressed, null where the archive has none); tile ids on the Hilbert curve.
 * - `tests/fixtures/sqlite.json`: SQLite databases (`tests/fixtures/archives/*.sqlite`) written by SQLite itself (Bun's
 *   `bun:sqlite`), pages of 512 to 65,536 bytes, rows longer than a page, an index, a table `WITHOUT ROWID`; the rows each table holds in rowid
 *   order and rows found through an index, as SQLite answers them.
 * - `tests/fixtures/mbtiles.json`: MBTiles files (`tests/fixtures/archives/*.mbtiles`) in both layouts the
 *   specification allows (a `tiles` table; `map` and `images`) and Planetiler's (`tiles_shallow` and `tiles_data`),
 *   their metadata and their tiles by level and position
 *   (rows counted from the north, gzipped tiles ungzipped), as SQLite answers the specification's query.
 *
 * Read by the TypeScript tests (`packages/typescript/test/cartography/archives.test.ts`, `geopackage.test.ts`) and by the
 * Rust tests (`crates/technique/graphic-engine/tests/sqlite.rs`, `crates/domain/layers/tests/archives.rs`).
 */

import { Database } from 'bun:sqlite';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync, gzipSync } from 'node:zlib';
import { PMTiles, type Source, zxyToTileId } from 'pmtiles';
import type { Geometry, Position } from '../../packages/typescript/src/util/geojson.ts';
import { writePmtiles } from '../../packages/typescript/test/cartography/pmtiles-writer.ts';

const root = join(import.meta.dir, '../..');
const fixtures = join(root, 'tests/fixtures');
const archives = join(fixtures, 'archives');
const version = (name: string) =>
  (JSON.parse(readFileSync(join(root, 'node_modules', name, 'package.json'), 'utf8')) as { version: string }).version;
const base64 = (bytes: Uint8Array) => Buffer.from(bytes).toString('base64');

mkdirSync(archives, { recursive: true });

/** Protomaps' reader over the bytes of an archive */
const bytesSource = (bytes: Uint8Array): Source => ({
  getKey: () => 'fixture',
  getBytes: async (offset, length) => ({ data: bytes.slice(offset, offset + length).buffer }),
});

/** The tiles of levels 0 to `maxZoom`, a few bytes each: every fourth along a row the same "sea" tile (runs of one
 * entry in the directories), the others their own */
const patternTiles = (maxZoom: number) =>
  Array.from({ length: maxZoom + 1 }, (_, z) =>
    Array.from({ length: 4 ** z }, (_, i) => {
      const [x, y] = [i % 2 ** z, Math.floor(i / 2 ** z)];
      const data = x % 4 === 0 ? new Uint8Array([0x5e, 0xa0]) : new Uint8Array([z, x & 255, x >> 8, y & 255, y >> 8]);

      return { z, x, y, data };
    }),
  ).flat();

const pmtilesArchives = [
  {
    name: 'tiny.pmtiles',
    about: 'vector tiles of levels 0 to 3 over Paris, gzipped, a leaf directory every 2 entries',
    bytes: new Uint8Array(readFileSync(join(root, 'packages/typescript/test/cartography/fixtures/tiny.pmtiles'))),
    ask: Array.from({ length: 4 }, (_, z) =>
      Array.from({ length: 4 ** z }, (_, i) => [z, i % 2 ** z, Math.floor(i / 2 ** z)]),
    ).flat(),
  },
  {
    name: 'leaves.pmtiles',
    about:
      'raster tiles of levels 0 to 5 (a few bytes each, runs of identical tiles), uncompressed, a leaf every 10 entries',
    bytes: writePmtiles(patternTiles(5), { tileType: 'png', leafSize: 10, metadata: { name: 'leaves' } }),
    ask: [...Array.from({ length: 64 }, (_, i) => [5, (i * 7) % 32, (i * 13) % 32]), [0, 0, 0], [3, 4, 4], [6, 0, 0]],
  },
  {
    name: 'leaves-gzip.pmtiles',
    about: 'the same tiles of levels 0 to 4, directories, metadata and tiles gzipped, a leaf every 7 entries',
    bytes: writePmtiles(patternTiles(4), { tileType: 'webp', gzip: true, leafSize: 7, bounds: [-10, 40, 10, 55] }),
    ask: [...Array.from({ length: 40 }, (_, i) => [4, (i * 5) % 16, (i * 3) % 16]), [5, 0, 0]],
  },
];

const pmtilesCases = await Promise.all(
  pmtilesArchives.map(async ({ name, about, bytes, ask }) => {
    writeFileSync(join(archives, name), bytes);

    const archive = new PMTiles(bytesSource(bytes));
    const header = await archive.getHeader();
    const tiles = await Promise.all(
      ask.map(async ([z = 0, x = 0, y = 0]) => {
        const tile = await archive.getZxy(z, x, y);

        return { z, x, y, bytes: tile ? base64(new Uint8Array(tile.data)) : null };
      }),
    );

    return {
      file: `archives/${name}`,
      about,
      header: {
        rootDirectoryOffset: header.rootDirectoryOffset,
        rootDirectoryLength: header.rootDirectoryLength,
        metadataOffset: header.jsonMetadataOffset,
        metadataLength: header.jsonMetadataLength,
        leafDirectoryOffset: header.leafDirectoryOffset,
        leafDirectoryLength: header.leafDirectoryLength,
        tileDataOffset: header.tileDataOffset,
        tileDataLength: header.tileDataLength,
        internalCompression: header.internalCompression,
        tileCompression: header.tileCompression,
        tileType: header.tileType,
        minZoom: header.minZoom,
        maxZoom: header.maxZoom,
        bounds: [header.minLon, header.minLat, header.maxLon, header.maxLat],
        center: [header.centerLon, header.centerLat, header.centerZoom],
      },
      metadata: await archive.getMetadata(),
      tiles,
    };
  }),
);

const tileIds = [
  [0, 0, 0],
  [1, 0, 0],
  [1, 1, 0],
  [1, 1, 1],
  [1, 0, 1],
  [5, 17, 9],
  [12, 2074, 1409],
  [16, 33195, 22547],
  [20, 1048575, 0],
  [24, 8388608, 5592405],
  [26, 67108863, 67108863],
].map(([z = 0, x = 0, y = 0]) => [z, x, y, zxyToTileId(z, x, y)]);

writeFileSync(
  join(fixtures, 'pmtiles.json'),
  `${JSON.stringify({
    about:
      'PMTiles v3 archives read by the reference reader; tile bytes decompressed (base64), null where the archive has none; tileIds: [z, x, y, id]; written by scripts/test/archives-fixture.ts',
    reference: `pmtiles ${version('pmtiles')} (Protomaps)`,
    archives: pmtilesCases,
    tileIds,
  })}\n`,
);

/** A value of a row as JSON: bytes in base64 under `blob` */
const jsonValue = (value: unknown) => (value instanceof Uint8Array ? { blob: base64(value) } : value);
const jsonRow = (row: Record<string, unknown>) =>
  Object.fromEntries(Object.entries(row).map(([key, value]) => [key, jsonValue(value)]));

/** Writes a database made by `fill` at `name`, returns it opened again for reading */
const database = (name: string, pageSize: number, fill: (db: Database) => void) => {
  const path = join(archives, name);

  rmSync(path, { force: true });

  const db = new Database(path);

  db.run(`PRAGMA page_size = ${pageSize}`);
  db.run('PRAGMA journal_mode = DELETE');
  fill(db);
  db.run('VACUUM');
  db.close();

  return new Database(path, { readonly: true });
};

/** Every kind of value, rows longer than a page (overflow pages), an INTEGER PRIMARY KEY, an index on two columns */
const fillThings = (rows: number) => (db: Database) => {
  db.run('CREATE TABLE things (id INTEGER PRIMARY KEY, label TEXT, score REAL, n INTEGER, data BLOB)');
  db.run('CREATE INDEX things_by_label ON things (label, n)');
  db.run('CREATE TABLE notes (title TEXT, body TEXT)');

  const insert = db.prepare('INSERT INTO things VALUES (?, ?, ?, ?, ?)');

  for (let i = 1; i <= rows; i += 1) {
    const size = i % 25 === 0 ? 5000 + i : i % 3;

    insert.run(
      i * 3,
      i % 5 === 0 ? null : `label ${i % 11}`,
      i % 4 === 0 ? null : i / 8,
      i % 2 ? -(2 ** (i % 50)) : i,
      new Uint8Array(size).map((_, k) => (k * i) & 255),
    );
  }
  db.run("INSERT INTO notes VALUES ('é', ?), ('empty', '')", ['ordinary words, '.repeat(1000)]);
};

const sqliteCases = [
  { name: 'pages-512.sqlite', pageSize: 512, rows: 120 },
  { name: 'pages-4096.sqlite', pageSize: 4096, rows: 200 },
  { name: 'pages-65536.sqlite', pageSize: 65536, rows: 60 },
].map(({ name, pageSize, rows }) => {
  const db = database(name, pageSize, fillThings(rows));
  const table = (sql: string) => db.query(sql).all() as Record<string, unknown>[];
  const lookups = [
    ['label 3', 3],
    ['label 0', 22],
    ['label 7', -128],
    ['label 9', 12345],
  ].map(([label, n]) => ({
    table: 'things',
    columns: ['label', 'n'],
    values: [label, n],
    row: (db
      .query('SELECT rowid AS rowid, * FROM things WHERE label = ? AND n = ? ORDER BY rowid LIMIT 1')
      .get(label as string, n as number) ?? null) as Record<string, unknown> | null,
  }));
  const result = {
    file: `archives/${name}`,
    pageSize,
    schema: table('SELECT type, name, tbl_name AS tableName, sql FROM sqlite_master ORDER BY rowid'),
    tables: {
      things: table('SELECT rowid AS rowid, * FROM things ORDER BY rowid').map(jsonRow),
      notes: table('SELECT rowid AS rowid, * FROM notes ORDER BY rowid').map(jsonRow),
    },
    lookups: lookups.map((lookup) => ({ ...lookup, row: lookup.row && jsonRow(lookup.row) })),
  };

  db.close();

  return result;
});

/** The keys a table may have: a table `WITHOUT ROWID` over several pages, an INTEGER primary key written after the
 * columns, names in quotes, indexes that do not hold every row or not in the usual order */
const fillKeys = (db: Database) => {
  db.run(
    'CREATE TABLE shallow (tile_row INTEGER, label TEXT, zoom INTEGER, id INTEGER, PRIMARY KEY (zoom, tile_row)) WITHOUT ROWID',
  );
  db.run(
    'CREATE TABLE apart (NOM TEXT, "Nom commune" TEXT, "Nom voie" TEXT, id INTEGER, PRIMARY KEY (id), UNIQUE (NOM))',
  );
  db.run('CREATE TABLE some (n INTEGER, m INTEGER, label TEXT COLLATE NOCASE)');
  db.run('CREATE INDEX some_large ON some (n) WHERE n > 5');
  db.run('CREATE INDEX some_descending ON some (m DESC)');
  db.run('CREATE INDEX some_labels ON some (label)');
  for (let i = 0; i < 400; i += 1) {
    const label = i % 40 === 7 ? `long ${i} `.repeat(200) : `row ${i}`;

    db.run('INSERT INTO shallow VALUES (?, ?, ?, ?)', [(i * 7) % 100, label, Math.floor(i / 100), i]);
  }
  for (let i = 1; i <= 20; i += 1) {
    db.run('INSERT INTO apart VALUES (?, ?, ?, ?)', [`nom ${i}`, `commune ${i}`, `voie ${i}`, i * 10]);
    db.run('INSERT INTO some VALUES (?, ?, ?)', [i, i, i % 2 ? `Label ${i}` : `label ${i}`]);
  }
};

const keysCase = () => {
  const db = database('keys.sqlite', 512, fillKeys);
  const rows = (sql: string) => (db.query(sql).all() as Record<string, unknown>[]).map(jsonRow);
  const lookup = (table: string, columns: string[], values: (string | number)[]) => ({
    table,
    columns,
    values,
    row:
      rows(
        `SELECT * FROM ${table} WHERE ${columns.map((c, i) => `${c} = ${JSON.stringify(values[i]).replaceAll('"', "'")}`).join(' AND ')}`,
      )[0] ?? null,
  });
  const result = {
    file: 'archives/keys.sqlite',
    pageSize: 512,
    schema: rows('SELECT type, name, tbl_name AS tableName, sql FROM sqlite_master ORDER BY rowid'),
    tables: {
      shallow: rows('SELECT * FROM shallow ORDER BY zoom, tile_row'),
      apart: rows('SELECT rowid AS rowid, * FROM apart ORDER BY rowid'),
      some: rows('SELECT rowid AS rowid, * FROM some ORDER BY rowid'),
    },
    lookups: [
      lookup('shallow', ['zoom', 'tile_row'], [2, 49]),
      lookup('shallow', ['zoom', 'tile_row'], [0, 0]),
      lookup('shallow', ['zoom', 'tile_row'], [3, 100]),
      lookup('shallow', ['id'], [207]),
      lookup('apart', ['id'], [70]),
      lookup('apart', ['nom'], ['nom 7']),
      lookup('some', ['n'], [3]),
      lookup('some', ['n'], [8]),
      lookup('some', ['m'], [3]),
      lookup('some', ['label'], ['Label 13']),
    ],
  };

  db.close();

  return result;
};

writeFileSync(
  join(fixtures, 'sqlite.json'),
  `${JSON.stringify({
    about:
      'SQLite databases written by SQLite, their schema (sqlite_master), each table in rowid order (`rowid` added), rows found through an index (the first in rowid order, null for none); bytes as { blob: base64 }; written by scripts/test/archives-fixture.ts',
    reference: `SQLite ${(new Database(':memory:').query('SELECT sqlite_version() AS v').get() as { v: string }).v}`,
    databases: [...sqliteCases, keysCase()],
  })}\n`,
);

const metadata = [
  ['name', 'fixture'],
  ['format', 'pbf'],
  ['minzoom', '0'],
  ['maxzoom', '3'],
  ['json', '{"vector_layers":[{"id":"roads"}]}'],
];
/** The tile bytes of z/x/y stored in a file: gzipped where y is even (as vector tiles are), raw elsewhere */
const stored = (z: number, x: number, y: number) => {
  const raw = new Uint8Array(z === 3 && x === 2 ? 5000 : 3).map((_, k) => (z * 31 + x * 7 + y * 3 + k) & 255);

  return y % 2 === 0 ? gzipSync(raw) : raw;
};
const levels = Array.from({ length: 4 }, (_, z) =>
  Array.from({ length: 4 ** z }, (_, i) => [z, i % 2 ** z, Math.floor(i / 2 ** z)] as const),
).flat();
const present = levels.filter(([z, x, y]) => (x + y + z) % 5 !== 0);

const mbtilesCases = [
  {
    name: 'tiles.mbtiles',
    about: 'a `tiles` table and its unique index',
    fill: (db: Database) => {
      db.run('CREATE TABLE metadata (name TEXT, value TEXT)');
      db.run('CREATE TABLE tiles (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB)');
      db.run('CREATE UNIQUE INDEX tile_index ON tiles (zoom_level, tile_column, tile_row)');
      for (const [name, value] of metadata) db.run('INSERT INTO metadata VALUES (?, ?)', [name ?? '', value ?? '']);
      for (const [z, x, y] of present) {
        db.run('INSERT INTO tiles VALUES (?, ?, ?, ?)', [z, x, 2 ** z - 1 - y, stored(z, x, y)]);
      }
    },
  },
  {
    name: 'deduplicated.mbtiles',
    about: '`map` and `images` tables (identical tiles kept once), the `tiles` view over them',
    fill: (db: Database) => {
      db.run('CREATE TABLE metadata (name TEXT, value TEXT)');
      db.run('CREATE TABLE map (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_id TEXT)');
      db.run('CREATE UNIQUE INDEX map_index ON map (zoom_level, tile_column, tile_row)');
      db.run('CREATE TABLE images (tile_data BLOB, tile_id TEXT)');
      db.run('CREATE UNIQUE INDEX images_id ON images (tile_id)');
      db.run(
        'CREATE VIEW tiles AS SELECT map.zoom_level AS zoom_level, map.tile_column AS tile_column, map.tile_row AS tile_row, images.tile_data AS tile_data FROM map JOIN images ON images.tile_id = map.tile_id',
      );
      for (const [name, value] of metadata) db.run('INSERT INTO metadata VALUES (?, ?)', [name ?? '', value ?? '']);
      for (const [z, x, y] of present) {
        // Every tile of an odd column the same image
        const id = x % 2 ? 'odd' : `${z}-${x}-${y}`;

        db.run('INSERT INTO map VALUES (?, ?, ?, ?)', [z, x, 2 ** z - 1 - y, id]);
        db.run('INSERT OR IGNORE INTO images VALUES (?, ?)', [stored(z, x, y), id]);
      }
    },
  },
  {
    name: 'compact.mbtiles',
    about: "Planetiler's default: `tiles_shallow` (WITHOUT ROWID) and `tiles_data`, the `tiles` view over them",
    fill: (db: Database) => {
      db.run('CREATE TABLE metadata (name TEXT, value TEXT)');
      // The statements of Planetiler's `Mbtiles.java`
      db.run(
        'CREATE TABLE tiles_shallow (zoom_level integer, tile_column integer, tile_row integer, tile_data_id integer, primary key(zoom_level,tile_column,tile_row)) without rowid',
      );
      db.run('CREATE TABLE tiles_data (tile_data_id integer primary key, tile_data blob)');
      db.run(
        'CREATE VIEW tiles AS select tiles_shallow.zoom_level as zoom_level, tiles_shallow.tile_column as tile_column, tiles_shallow.tile_row as tile_row, tiles_data.tile_data as tile_data from tiles_shallow join tiles_data on tiles_shallow.tile_data_id = tiles_data.tile_data_id',
      );
      for (const [name, value] of metadata) db.run('INSERT INTO metadata VALUES (?, ?)', [name ?? '', value ?? '']);
      present.forEach(([z, x, y], i) => {
        // Every tile of an odd column the same image
        const id = x % 2 ? 0 : i + 1;

        db.run('INSERT INTO tiles_shallow VALUES (?, ?, ?, ?)', [z, x, 2 ** z - 1 - y, id]);
        db.run('INSERT OR IGNORE INTO tiles_data VALUES (?, ?)', [id, stored(z, x, y)]);
      });
    },
  },
].map(({ name, about, fill }) => {
  const db = database(name, 1024, fill);
  const tile = db.query('SELECT tile_data FROM tiles WHERE zoom_level = ? AND tile_column = ? AND tile_row = ?');
  const tiles = [...levels, [4, 0, 0] as const].map(([z, x, y]) => {
    const row = tile.get(z, x, 2 ** z - 1 - y) as { tile_data: Uint8Array } | null;
    const bytes =
      row && (row.tile_data[0] === 0x1f && row.tile_data[1] === 0x8b ? gunzipSync(row.tile_data) : row.tile_data);

    return { z, x, y, bytes: bytes ? base64(bytes) : null };
  });
  const result = {
    file: `archives/${name}`,
    about,
    metadata: Object.fromEntries(
      (db.query('SELECT name, value FROM metadata').all() as { name: string; value: string }[]).map((r) => [
        r.name,
        r.value,
      ]),
    ),
    tiles,
  };

  db.close();

  return result;
});

writeFileSync(
  join(fixtures, 'mbtiles.json'),
  `${JSON.stringify({
    about:
      'MBTiles files in their three layouts, read by SQLite with the specification query (rows counted from the south in the file, from the north here: y), gzipped tiles ungzipped, bytes in base64, null where the file has none; written by scripts/test/archives-fixture.ts',
    reference: 'MBTiles 1.3 (mapbox/mbtiles-spec) through SQLite',
    files: mbtilesCases,
  })}\n`,
);

// GeoPackage: two tile tables, each in its own grid and CRS, read by SQLite; the second's name needs encoding in a URL
const geoPackagePath = join(archives, 'tiles.gpkg');

rmSync(geoPackagePath, { force: true });

const gpkg = new Database(geoPackagePath);

gpkg.run(
  'CREATE TABLE gpkg_spatial_ref_sys (srs_name TEXT, srs_id INTEGER PRIMARY KEY, organization TEXT, organization_coordsys_id INTEGER, definition TEXT, description TEXT)',
);
gpkg.run(
  `INSERT INTO gpkg_spatial_ref_sys VALUES ('RGF93 / Lambert-93', 2154, 'EPSG', 2154, 'undefined', ''), ('A local grid', 100001, 'NONE', 100001, 'PROJCS["Local",GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563]],PRIMEM["Greenwich",0],UNIT["degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",0],PARAMETER["central_meridian",3],PARAMETER["scale_factor",0.9996],PARAMETER["false_easting",500000],PARAMETER["false_northing",0],UNIT["metre",1]]', '')`,
);
gpkg.run(
  'CREATE TABLE gpkg_contents (table_name TEXT PRIMARY KEY, data_type TEXT, identifier TEXT, description TEXT, srs_id INTEGER)',
);
gpkg.run(
  "INSERT INTO gpkg_contents VALUES ('ortho', 'tiles', 'Ortho', '', 2154), ('sites', 'features', 'Sites', '', 2154), ('plan IGN/2024', 'tiles', 'Plan', '', 100001)",
);
gpkg.run(
  'CREATE TABLE gpkg_tile_matrix_set (table_name TEXT PRIMARY KEY, srs_id INTEGER, min_x REAL, min_y REAL, max_x REAL, max_y REAL)',
);
gpkg.run(
  "INSERT INTO gpkg_tile_matrix_set VALUES ('ortho', 2154, 640000, 6850000, 665600, 6875600), ('plan IGN/2024', 100001, 400000, 5400000, 451200, 5425600)",
);
gpkg.run(
  'CREATE TABLE gpkg_tile_matrix (table_name TEXT, zoom_level INTEGER, matrix_width INTEGER, matrix_height INTEGER, tile_width INTEGER, tile_height INTEGER, pixel_x_size REAL, pixel_y_size REAL, PRIMARY KEY (table_name, zoom_level))',
);
gpkg.run(
  "INSERT INTO gpkg_tile_matrix VALUES ('ortho', 0, 1, 1, 256, 256, 100, 100), ('ortho', 1, 2, 2, 256, 256, 50, 50), ('plan IGN/2024', 3, 2, 1, 512, 512, 50, 25)",
);

const geoPackageTables = ['ortho', 'plan IGN/2024'].map((table) => {
  gpkg.run(
    `CREATE TABLE "${table}" (id INTEGER PRIMARY KEY AUTOINCREMENT, zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB, UNIQUE (zoom_level, tile_column, tile_row))`,
  );

  const matrices = gpkg
    .query(
      'SELECT zoom_level AS z, matrix_width AS w, matrix_height AS h, tile_width AS tw, tile_height AS th, pixel_x_size AS px, pixel_y_size AS py FROM gpkg_tile_matrix WHERE table_name = ? ORDER BY zoom_level',
    )
    .all(table) as { z: number; w: number; h: number; tw: number; th: number; px: number; py: number }[];
  const set = gpkg
    .query('SELECT srs_id AS srs, min_x AS x, max_y AS y FROM gpkg_tile_matrix_set WHERE table_name = ?')
    .get(table) as { srs: number; x: number; y: number };
  const srs = gpkg
    .query(
      'SELECT organization, organization_coordsys_id AS code, definition FROM gpkg_spatial_ref_sys WHERE srs_id = ?',
    )
    .get(set.srs) as { organization: string; code: number; definition: string };
  const positions = matrices.flatMap(({ z, w, h }) =>
    Array.from({ length: w * h }, (_, i) => [z, i % w, Math.floor(i / w)] as const),
  );
  const insert = gpkg.query(
    `INSERT INTO "${table}" (zoom_level, tile_column, tile_row, tile_data) VALUES (?, ?, ?, ?)`,
  );

  // Every tile but the last of the deepest level; rows from the north, as GeoPackage counts them
  positions.slice(0, -1).forEach(([z, x, y]) => {
    insert.run(
      z,
      x,
      y,
      new Uint8Array(3 + table.length).map((_, k) => (z * 31 + x * 7 + y * 3 + k) & 255),
    );
  });

  return {
    table,
    srs: { id: set.srs, ...srs },
    matrices: matrices.map(({ z, w, h, tw, th, px, py }) => ({
      id: String(z),
      resolution: px,
      resolutionY: py,
      origin: [set.x, set.y],
      tileWidth: tw,
      tileHeight: th,
      matrixWidth: w,
      matrixHeight: h,
    })),
    tiles: positions.map(([z, x, y]) => {
      const row = gpkg
        .query(`SELECT tile_data AS data FROM "${table}" WHERE zoom_level = ? AND tile_column = ? AND tile_row = ?`)
        .get(z, x, y) as { data: Uint8Array } | null;

      return { z, x, y, bytes: row ? base64(row.data) : null };
    }),
  };
});

gpkg.close();
writeFileSync(
  join(fixtures, 'geopackage.json'),
  `${JSON.stringify({
    about:
      "A GeoPackage's tile tables (tests/fixtures/archives/tiles.gpkg) as SQLite answers: each table's CRS, its levels as a tile matrix set's (the top-left corner from gpkg_tile_matrix_set), its tiles by level and position (rows from the north), bytes in base64, null where the table has none; written by scripts/test/archives-fixture.ts",
    reference: 'OGC GeoPackage 1.3 (12-128r18) through SQLite',
    file: 'archives/tiles.gpkg',
    tables: geoPackageTables,
  })}\n`,
);

// GeoPackage features: every type of geometry, holes, heights, none; every type of column; rows over several pages
/** A geometry's WKB, little-endian, its Z in ISO's codes */
const wkbOf = (geometry: Geometry): Buffer => {
  const u32 = (value: number) => {
    const bytes = Buffer.alloc(4);

    bytes.writeUInt32LE(value);

    return bytes;
  };
  const position = (p: Position) => Buffer.from(new Float64Array(p).buffer);
  const list = <T>(items: readonly T[], write: (item: T) => Buffer) =>
    Buffer.concat([u32(items.length), ...items.map(write)]);
  const line = (positions: readonly Position[]) => list(positions, position);
  const part = (code: number, z: boolean, body: Buffer) =>
    Buffer.concat([Buffer.from([1]), u32(code + (z ? 1000 : 0)), body]);

  switch (geometry.type) {
    case 'Point':
      return part(1, geometry.coordinates.length > 2, position(geometry.coordinates));
    case 'LineString':
      return part(2, (geometry.coordinates[0]?.length ?? 2) > 2, line(geometry.coordinates));
    case 'Polygon':
      return part(3, (geometry.coordinates[0]?.[0]?.length ?? 2) > 2, list(geometry.coordinates, line));
    case 'MultiPoint':
      return part(
        4,
        false,
        list(geometry.coordinates, (c) => wkbOf({ type: 'Point', coordinates: c })),
      );
    case 'MultiLineString':
      return part(
        5,
        false,
        list(geometry.coordinates, (c) => wkbOf({ type: 'LineString', coordinates: c })),
      );
    case 'MultiPolygon':
      return part(
        6,
        false,
        list(geometry.coordinates, (c) => wkbOf({ type: 'Polygon', coordinates: c })),
      );
    case 'GeometryCollection':
      return part(7, false, list(geometry.geometries, wkbOf));
  }
};

const [x, y] = [652000, 6862000];
const ring = (size: number): Position[] => [
  [x, y],
  [x + size, y],
  [x + size, y + size],
  [x, y],
];
const geometriesWritten: (Geometry | null)[] = [
  { type: 'Point', coordinates: [x + 0.25, y, 35.5] },
  { type: 'LineString', coordinates: ring(10) },
  { type: 'Polygon', coordinates: [ring(100), ring(10)] },
  {
    type: 'MultiPoint',
    coordinates: [
      [x, y],
      [x + 1, y],
    ],
  },
  { type: 'MultiLineString', coordinates: [ring(5), ring(6)] },
  { type: 'MultiPolygon', coordinates: [[ring(100), ring(10)], [ring(7)]] },
  {
    type: 'GeometryCollection',
    geometries: [
      { type: 'Point', coordinates: [x, y] },
      { type: 'LineString', coordinates: ring(3) },
    ],
  },
  null,
  // Past a page: its overflow pages
  { type: 'LineString', coordinates: Array.from({ length: 700 }, (_, i): Position => [x + i, y + i / 8]) },
  ...Array.from({ length: 150 }, (_, i): Geometry => ({ type: 'Point', coordinates: [x + i, y - i] })),
];
const featuresPath = join(archives, 'features.gpkg');

rmSync(featuresPath, { force: true });

const featuresFile = new Database(featuresPath);

[
  'CREATE TABLE gpkg_spatial_ref_sys (srs_name TEXT, srs_id INTEGER PRIMARY KEY, organization TEXT, organization_coordsys_id INTEGER, definition TEXT, description TEXT)',
  "INSERT INTO gpkg_spatial_ref_sys VALUES ('RGF93 / Lambert-93', 2154, 'EPSG', 2154, 'undefined', '')",
  'CREATE TABLE gpkg_contents (table_name TEXT PRIMARY KEY, data_type TEXT, identifier TEXT, description TEXT, srs_id INTEGER)',
  "INSERT INTO gpkg_contents VALUES ('sites', 'features', 'Sites', 'Some sites', 2154), ('notes', 'attributes', 'Notes', '', NULL)",
  'CREATE TABLE gpkg_geometry_columns (table_name TEXT, column_name TEXT, geometry_type_name TEXT, srs_id INTEGER, z INTEGER, m INTEGER, PRIMARY KEY (table_name, column_name))',
  "INSERT INTO gpkg_geometry_columns VALUES ('sites', 'Shape', 'GEOMETRY', 2154, 2, 0)",
  'CREATE TABLE sites (fid INTEGER PRIMARY KEY AUTOINCREMENT, Shape BLOB, name TEXT, "Nom commune" TEXT, "Nom voie" TEXT, HAUTEUR REAL, floors INTEGER, photo BLOB)',
  'CREATE TABLE notes (id INTEGER PRIMARY KEY, note TEXT)',
  "INSERT INTO notes VALUES (4, 'une « note »')",
].forEach((sql) => {
  featuresFile.run(sql);
});
geometriesWritten.forEach((geometry, i) => {
  // Its header: `GP`, version 0, little-endian without an envelope (an empty geometry flagged so), the SRS's id
  const header = Buffer.from([0x47, 0x50, 0, geometry ? 1 : 0x11, 0x6a, 0x08, 0, 0]);
  const blob = Buffer.concat([header, geometry ? wkbOf(geometry) : Buffer.alloc(0)]);

  featuresFile
    .query(
      'INSERT INTO sites (Shape, name, "Nom commune", "Nom voie", HAUTEUR, floors, photo) VALUES (?, ?, ?, ?, ?, ?, ?)',
    )
    .run(blob, i % 5 === 4 ? null : `Site « ${i} »\n`, `commune ${i % 3}`, `voie ${i}`, i / 4, i - 3, Buffer.from([i]));
});

const featureTables = [
  {
    table: 'sites',
    srs: 2154,
    columns: 'fid, name, "Nom commune", "Nom voie", HAUTEUR, floors',
    geometries: geometriesWritten,
  },
  { table: 'notes', srs: null, columns: 'id, note', geometries: [null] },
].map(({ table, srs, columns, geometries }) => ({
  table,
  srs,
  features: (featuresFile.query(`SELECT ${columns} FROM ${table} ORDER BY rowid`).all() as object[]).map(
    (properties, i) => ({ type: 'Feature', geometry: geometries[i] ?? null, properties }),
  ),
}));

featuresFile.close();
writeFileSync(
  join(fixtures, 'geopackage-features.json'),
  `${JSON.stringify({
    about:
      "A GeoPackage's feature tables (tests/fixtures/archives/features.gpkg): each row's columns as SQLite answers, without its blobs, its geometry as it was written in WKB, in the table's CRS (srs, null for none); written by scripts/test/archives-fixture.ts",
    reference: 'GeoPackage 1.3 (OGC 12-128) through SQLite, OGC 06-103r4 WKB',
    tables: featureTables,
  })}\n`,
);

console.log('tests/fixtures/{pmtiles,sqlite,mbtiles,geopackage,geopackage-features}.json written');
