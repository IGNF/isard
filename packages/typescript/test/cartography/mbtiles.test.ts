/** MBTiles files: their metadata and their tiles, in either layout, read in place */
import { Database } from 'bun:sqlite';
import { describe, expect, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { mbtilesOf, mbtilesTile, mbtilesUrl } from '../../src/cartography/mbtiles.ts';
import { SqliteFile } from '../../src/data/sqlite.ts';

/** An MBTiles file made by `fill`, read from its bytes */
const made = (fill: (db: Database) => void) => {
  const dir = mkdtempSync(join(tmpdir(), 'isard-mbtiles-'));
  const path = join(dir, 'test.mbtiles');
  const db = new Database(path);

  db.run('CREATE TABLE metadata (name TEXT, value TEXT)');
  db.run(
    `INSERT INTO metadata VALUES ('format', 'pbf'), ('maxzoom', '3'), ('json', '{"vector_layers":[{"id":"roads"}]}')`,
  );
  fill(db);
  db.close();

  const bytes = readFileSync(path);

  rmSync(dir, { recursive: true });

  return mbtilesOf(new SqliteFile(async (offset, length) => new Uint8Array(bytes.subarray(offset, offset + length))));
};

describe('MBTiles', () => {
  test('its metadata; its tiles by level and position, rows from the south, gzipped ones ungzipped', async () => {
    const file = made((db) => {
      db.run('CREATE TABLE tiles (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB)');
      db.run('CREATE UNIQUE INDEX tile_index ON tiles (zoom_level, tile_column, tile_row)');
      // Level 2, column 1, the second row from the north: the third from the south
      db.run('INSERT INTO tiles VALUES (2, 1, 2, ?)', [gzipSync(new Uint8Array([1, 2, 3]))]);
      db.run('INSERT INTO tiles VALUES (2, 1, 1, ?)', [new Uint8Array([9])]);
    });

    expect(await file.metadata()).toMatchObject({ format: 'pbf', maxzoom: '3' });
    expect(await file.tile(2, 1, 1)).toEqual(new Uint8Array([1, 2, 3]));
    expect(await file.tile(2, 1, 2)).toEqual(new Uint8Array([9]));
    expect(await file.tile(2, 0, 0)).toBeUndefined();
  });

  test('a deduplicated file: its map of positions to the images they share', async () => {
    const file = made((db) => {
      db.run('CREATE TABLE map (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_id TEXT)');
      db.run('CREATE UNIQUE INDEX map_index ON map (zoom_level, tile_column, tile_row)');
      db.run('CREATE TABLE images (tile_data BLOB, tile_id TEXT)');
      db.run('CREATE UNIQUE INDEX images_id ON images (tile_id)');
      db.run("INSERT INTO map VALUES (1, 0, 0, 'sea'), (1, 1, 0, 'sea'), (1, 0, 1, 'land')");
      db.run("INSERT INTO images VALUES (?, 'sea'), (?, 'land')", [new Uint8Array([7]), new Uint8Array([8])]);
    });

    expect(await file.tile(1, 0, 1)).toEqual(new Uint8Array([7]));
    expect(await file.tile(1, 1, 1)).toEqual(new Uint8Array([7]));
    expect(await file.tile(1, 0, 0)).toEqual(new Uint8Array([8]));
    expect(await file.tile(1, 1, 0)).toBeUndefined();
  });

  test('its URLs: mbtiles:// against the page, a tile URL for the workers', () => {
    expect(mbtilesUrl('mbtiles://data/alps.mbtiles', 'https://example.org/map/')).toBe(
      'https://example.org/map/data/alps.mbtiles',
    );
    expect(mbtilesUrl('https://example.org/alps.mbtiles')).toBeUndefined();
    expect(mbtilesTile('https://example.org/1/2/3.png')).toBe(false);
  });
});
