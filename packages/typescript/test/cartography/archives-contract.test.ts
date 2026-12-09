/** The tile archives against their references: PMTiles read as Protomaps' reader reads them
 * (`tests/fixtures/pmtiles.json`), MBTiles as SQLite answers the specification's query (`tests/fixtures/mbtiles.json`),
 * both written by `scripts/test/archives-fixture.ts`. The Rust readers read the same files
 * (`crates/domain/layers/tests/archives.rs`). */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { mbtilesOf } from '../../src/cartography/mbtiles.ts';
import { PMTiles, zxyToTileId } from '../../src/cartography/pmtiles.ts';
import { SqliteFile } from '../../src/data/sqlite.ts';

interface Tile {
  z: number;
  x: number;
  y: number;
  bytes: string | null;
}

const fixtures = join(import.meta.dir, '../../../../tests/fixtures');
const read = <T>(name: string) => JSON.parse(readFileSync(join(fixtures, name), 'utf8')) as T;
const pmtiles = read<{
  archives: { file: string; header: Record<string, unknown>; metadata: unknown; tiles: Tile[] }[];
  tileIds: [number, number, number, number][];
}>('pmtiles.json');
const mbtiles = read<{ files: { file: string; metadata: Record<string, string>; tiles: Tile[] }[] }>('mbtiles.json');
const base64 = (bytes: Uint8Array | undefined) => (bytes ? Buffer.from(bytes).toString('base64') : null);

describe('PMTiles against Protomaps’ reader (tests/fixtures/pmtiles.json)', () => {
  test('tile ids on the Hilbert curve', () => {
    for (const [z, x, y, id] of pmtiles.tileIds) expect(zxyToTileId(z, x, y)).toBe(id);
  });

  for (const archive of pmtiles.archives) {
    test(`${archive.file}: its header, its metadata, its tiles`, async () => {
      const reader = new PMTiles(new Blob([readFileSync(join(fixtures, archive.file))]));
      const header = await reader.header();
      const types = ['unknown', 'mvt', 'png', 'jpeg', 'webp', 'avif'];

      expect({ ...header, tileType: types.indexOf(header.tileType) }).toEqual(archive.header as never);
      expect(await reader.metadata()).toEqual(archive.metadata as never);
      for (const { z, x, y, bytes } of archive.tiles) {
        expect([z, x, y, base64(await reader.tile(z, x, y))]).toEqual([z, x, y, bytes]);
      }
    });
  }
});

describe('MBTiles against SQLite (tests/fixtures/mbtiles.json)', () => {
  for (const expected of mbtiles.files) {
    test(`${expected.file}: its metadata, its tiles`, async () => {
      const bytes = readFileSync(join(fixtures, expected.file));
      const file = mbtilesOf(
        new SqliteFile(async (offset, length) => new Uint8Array(bytes.subarray(offset, offset + length))),
      );

      expect(await file.metadata()).toEqual(expected.metadata);
      for (const { z, x, y, bytes: tile } of expected.tiles) {
        expect([z, x, y, base64(await file.tile(z, x, y))]).toEqual([z, x, y, tile]);
      }
    });
  }
});
