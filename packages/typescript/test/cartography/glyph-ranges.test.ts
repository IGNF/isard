/**
 * The page's glyph ranges reader against the reference (`tests/fixtures/glyphs.json`, written by
 * `bun scripts/test/glyphs-fixture.ts` from `pbf` with MapLibre's glyph schema): every glyph's metrics and bitmap
 */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { glyphAdvances, parseGlyphs } from '../../src/cartography/glyph-ranges.ts';

const root = join(import.meta.dir, '../../../..');

interface ReferenceGlyph {
  id: number;
  width: number;
  height: number;
  left: number;
  top: number;
  advance: number;
  bitmap: number;
  hash: number;
}

const fixture = JSON.parse(readFileSync(join(root, 'tests/fixtures/glyphs.json'), 'utf8')) as {
  ranges: { url: string; file: string; glyphs: ReferenceGlyph[] }[];
};

const fnv = (bytes: Uint8Array): number =>
  bytes.reduce((hash, byte) => Math.imul(hash ^ byte, 0x01000193) >>> 0, 0x811c9dc5);

describe('glyph ranges', () => {
  for (const range of fixture.ranges) {
    test(`reads ${decodeURIComponent(range.url.split('/fonts/')[1] ?? range.url)} as the reference does`, () => {
      const bytes = gunzipSync(readFileSync(join(root, range.file)));
      const buffer = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
      const read = [...parseGlyphs(buffer)].map(([id, { glyph, bitmap }]) => ({
        id,
        width: glyph.width,
        height: glyph.height,
        left: glyph.left,
        top: glyph.top,
        advance: glyph.advance,
        bitmap: bitmap.length,
        hash: fnv(bitmap),
      }));

      expect(read).toEqual(range.glyphs);
      expect([...glyphAdvances(buffer)]).toEqual(range.glyphs.map((g) => [g.id, g.advance]));
    });
  }
});
