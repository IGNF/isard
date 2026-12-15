/** SQLite files read in place: real databases made by Bun's SQLite, read back page by page */
import { Database } from 'bun:sqlite';
import { describe, expect, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { columnsOf, SqliteFile, uniquesOf } from '../../src/data/sqlite.ts';

/** A database made by `fill` in a file, its bytes, and how many reads asked for them */
const made = (fill: (db: Database) => void, pageSize = 1024) => {
  const dir = mkdtempSync(join(tmpdir(), 'isard-sqlite-'));
  const path = join(dir, 'test.db');
  const db = new Database(path);

  db.run(`PRAGMA page_size = ${pageSize}`);
  // One transaction: each insert in its own would wait for the disk, seconds on a CI runner
  db.transaction(() => fill(db))();
  db.close();

  const bytes = readFileSync(path);

  rmSync(dir, { recursive: true });

  const reads: [number, number][] = [];
  const file = new SqliteFile(async (offset, length) => {
    reads.push([offset, length]);

    return new Uint8Array(bytes.subarray(offset, offset + length));
  });

  return { file, reads, size: bytes.length };
};

/** Tiles of four levels, an index on their position, some of their data longer than a page */
const tiles = (db: Database) => {
  db.run('CREATE TABLE tiles (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB)');
  db.run('CREATE UNIQUE INDEX tile_index ON tiles (zoom_level, tile_column, tile_row)');

  const insert = db.prepare('INSERT INTO tiles VALUES (?, ?, ?, ?)');

  for (let z = 0; z < 4; z += 1) {
    for (let x = 0; x < 2 ** z; x += 1) {
      for (let y = 0; y < 2 ** z; y += 1) {
        const size = (x + y) % 3 === 0 ? 3000 : 20;

        insert.run(z, x, y, new Uint8Array(size).fill((z * 16 + x * 4 + y) & 255));
      }
    }
  }
};

describe('SQLite files', () => {
  test('the schema, a table scanned in order, its rows by name, an INTEGER PRIMARY KEY as the id', async () => {
    const { file } = made((db) => {
      db.run('CREATE TABLE metadata (name TEXT, value TEXT)');
      db.run("INSERT INTO metadata VALUES ('name', 'Test'), ('format', 'png'), ('bounds', '-180,-85,180,85')");
      db.run('CREATE TABLE things (id INTEGER PRIMARY KEY AUTOINCREMENT, label TEXT, score REAL, n INTEGER)');
      db.run("INSERT INTO things (label, score, n) VALUES ('a', 1.5, -3), ('b', NULL, 1099511627776)");
    });
    const schema = await file.schema();
    const records = [];

    for await (const r of file.records('things')) records.push(r);
    expect(schema.map((e) => [e.type, e.name])).toEqual(
      expect.arrayContaining([
        ['table', 'metadata'],
        ['table', 'things'],
      ]),
    );
    expect(records).toEqual([
      { id: 1, label: 'a', score: 1.5, n: -3 },
      { id: 2, label: 'b', score: null, n: 1099511627776 },
    ]);
    expect(await file.first('metadata', ['name'], ['format'])).toEqual({ name: 'format', value: 'png' });
  });

  test('a row found through an index of several columns, over interior pages, its blob across overflow pages', async () => {
    const { file, reads, size } = made(tiles);
    const tile = await file.first('tiles', ['zoom_level', 'tile_column', 'tile_row'], [3, 6, 3]);
    // Its two overflow pages in one read, beside the header, the schema, the index's and the table's pages
    const blocks = reads.filter(([, n]) => n > 1024);

    expect(blocks).toEqual([[expect.any(Number), 2 * 1024]]);

    expect(tile?.tile_data).toEqual(new Uint8Array(3000).fill((3 * 16 + 6 * 4 + 3) & 255));
    expect(await file.first('tiles', ['zoom_level', 'tile_column', 'tile_row'], [2, 1, 1])).toMatchObject({
      tile_data: new Uint8Array(20).fill((2 * 16 + 4 + 1) & 255),
    });
    expect(await file.first('tiles', ['zoom_level', 'tile_column', 'tile_row'], [5, 0, 0])).toBeUndefined();
    // Pages of a kilobyte read as needed: not the whole file
    expect(reads.reduce((sum, [, n]) => sum + n, 0)).toBeLessThan(size / 2);

    let count = 0;

    for await (const _ of file.records('tiles')) count += 1;
    expect(count).toBe(1 + 4 + 16 + 64);
  });

  test('without an index, a scan; columns of CREATE statements', async () => {
    const { file } = made((db) => {
      db.run('CREATE TABLE plain (a INTEGER, b TEXT)');
      db.run("INSERT INTO plain VALUES (1, 'one'), (2, 'two')");
    });

    expect(await file.first('plain', ['a'], [2])).toEqual({ a: 2, b: 'two' });
    expect(columnsOf('CREATE TABLE "t" ("id" INTEGER PRIMARY KEY, geom BLOB, CONSTRAINT x UNIQUE (geom))')).toEqual({
      names: ['id', 'geom'],
      rowidAlias: 0,
    });
    expect(columnsOf('CREATE INDEX i ON t (zoom_level, tile_column)').names).toEqual(['zoom_level', 'tile_column']);
    // NOT NULL between the type and the key
    expect(columnsOf('CREATE TABLE s (srs_name TEXT, srs_id INTEGER NOT NULL PRIMARY KEY)').rowidAlias).toBe(1);
    await expect(new SqliteFile(async () => new Uint8Array(100)).schema()).rejects.toThrow();
  });

  test("a table's UNIQUE constraint: the index SQLite made for it found and used", async () => {
    const { file } = made((db) => {
      db.run(
        'CREATE TABLE ortho (id INTEGER PRIMARY KEY AUTOINCREMENT, zoom_level INTEGER NOT NULL, tile_column INTEGER NOT NULL, tile_row INTEGER NOT NULL, tile_data BLOB NOT NULL, UNIQUE (zoom_level, tile_column, tile_row))',
      );

      const insert = db.prepare('INSERT INTO ortho (zoom_level, tile_column, tile_row, tile_data) VALUES (?, ?, ?, ?)');

      for (let x = 0; x < 300; x += 1) insert.run(8, x, x % 7, new Uint8Array([x & 255]));
    });
    const schema = await file.schema();
    const auto = schema.find((e) => e.name === 'sqlite_autoindex_ortho_1');

    expect(auto).toMatchObject({ type: 'index', sql: '' });
    expect(await file.index('ortho', ['zoom_level', 'tile_column', 'tile_row'])).toBe(auto?.rootPage);
    expect(await file.first('ortho', ['zoom_level', 'tile_column', 'tile_row'], [8, 250, 250 % 7])).toMatchObject({
      tile_data: new Uint8Array([250]),
    });
    expect(
      uniquesOf('CREATE TABLE t (a TEXT UNIQUE, b INTEGER PRIMARY KEY, c, CONSTRAINT k PRIMARY KEY (c, a))'),
    ).toEqual([['a'], ['c', 'a']]);
  });
});
