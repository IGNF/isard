/**
 * Writes the glyph ranges' contract test fixture, `tests/fixtures/glyphs.json`, from the reference reader: `pbf` with
 * the glyphs' schema as MapLibre GL JS reads it (`src/style/parse_glyph_pbf.ts`: the font stacks in field 1, their
 * glyphs in field 3, a glyph's id, bitmap, width, height, left, top and advance in fields 1 to 7). Never edited by
 * hand: run this again when a range changes.
 *
 *   bun scripts/test/glyphs-fixture.ts
 *
 * A code point given twice in a range keeps its last glyph, as MapLibre's glyph manager stores them by id (Source Sans
 * Pro gives one twice).
 *
 * Its ranges are files the visual tests recorded (`tests/visual/fixtures/`, found by their URL in the manifest); each
 * is read by the TypeScript test (`packages/typescript/test/cartography/glyph-ranges.test.ts`) and by the Rust test
 * (`crates/domain/layers/tests/glyphs.rs`), which compare every glyph's metrics and the FNV-1a hash of its bitmap.
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { PbfReader } from 'pbf';

const root = join(import.meta.dir, '../..');
const version = (name: string) =>
  (JSON.parse(readFileSync(join(root, 'node_modules', name, 'package.json'), 'utf8')) as { version: string }).version;

/** The glyph ranges read: the URLs the visual tests recorded */
const RANGES = [
  'https://tiles.openfreemap.org/fonts/Noto%20Sans%20Regular/0-255.pbf',
  'https://data.geopf.fr/annexes/ressources/vectorTiles/fonts/Source%20Sans%20Pro%20Regular/0-255.pbf',
];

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

/** FNV-1a over bytes, as the tests hash a bitmap */
const fnv = (bytes: Uint8Array): number => {
  let hash = 0x811c9dc5;

  for (const byte of bytes) {
    hash = Math.imul(hash ^ byte, 0x01000193) >>> 0;
  }

  return hash;
};

/** A glyph as the reference reads it, its bitmap whole */
type ReadGlyph = Omit<ReferenceGlyph, 'bitmap' | 'hash'> & { pixels: Uint8Array };

/** A range's glyphs as MapLibre reads them */
const readGlyphs = (bytes: Uint8Array): ReferenceGlyph[] => {
  const glyphs: ReferenceGlyph[] = [];
  const readGlyph = (tag: number, glyph: ReadGlyph, pbf: PbfReader) => {
    if (tag === 1) glyph.id = pbf.readVarint();
    else if (tag === 2) glyph.pixels = pbf.readBytes();
    else if (tag === 3) glyph.width = pbf.readVarint();
    else if (tag === 4) glyph.height = pbf.readVarint();
    else if (tag === 5) glyph.left = pbf.readSVarint();
    else if (tag === 6) glyph.top = pbf.readSVarint();
    else if (tag === 7) glyph.advance = pbf.readVarint();
  };
  const readStack = (tag: number, _: unknown, pbf: PbfReader) => {
    if (tag !== 3) return;

    const empty: ReadGlyph = { id: 0, width: 0, height: 0, left: 0, top: 0, advance: 0, pixels: new Uint8Array() };
    const { pixels, ...glyph } = pbf.readMessage(readGlyph, empty);

    glyphs.push({ ...glyph, bitmap: pixels.length, hash: fnv(pixels) });
  };

  new PbfReader(bytes).readFields((tag, _, pbf) => {
    if (tag === 1) pbf.readMessage(readStack, undefined);
  }, undefined);

  // A code point given twice keeps its last glyph, as MapLibre's glyph manager stores them by id
  const last = new Map(glyphs.map((glyph) => [glyph.id, glyph]));

  return [...last.values()].map(({ id, width, height, left, top, advance, bitmap, hash }) => ({
    id,
    width,
    height,
    left,
    top,
    advance,
    bitmap,
    hash,
  }));
};

const manifest = JSON.parse(readFileSync(join(root, 'tests/visual/fixtures/manifest.json'), 'utf8')) as Record<
  string,
  { url: string }
>;
const recorded = (url: string): string => {
  const key = Object.entries(manifest).find(([, entry]) => entry.url === url)?.[0];

  if (key === undefined) throw new Error(`${url} is not recorded by the visual tests`);

  return `tests/visual/fixtures/${key}.gz`;
};

const fixture = {
  reference: `pbf ${version('pbf')} with MapLibre GL JS's glyph schema (parse_glyph_pbf.ts)`,
  ranges: RANGES.map((url) => {
    const file = recorded(url);

    return { url, file, glyphs: readGlyphs(gunzipSync(readFileSync(join(root, file)))) };
  }),
};
const out = join(root, 'tests/fixtures/glyphs.json');

writeFileSync(out, `${JSON.stringify(fixture, null, 2)}\n`);
console.log(`${out}: ${fixture.ranges.map((r) => `${r.glyphs.length} glyphs`).join(', ')}`);
