/**
 * Writes the text shaping's characterization, `tests/fixtures/text-shaping.json`: the page's `shape`
 * (`packages/typescript/src/cartography/glyphs.ts`, the only complete shaping before slice 16.3) on texts that cover its
 * cases (one line, wrapped at `text-max-width`, cut at `\n`, parts at their own scale and font, the nine anchors, an
 * offset, a line height, glyphs missing, nothing with ink), each with its quads, its ink box and its layout box. Recorded
 * once on the legacy shaping, then read by the Rust one (`crates/technique/graphic-engine/tests/text_shaping.rs`).
 *
 *   bun scripts/test/text-shaping-fixture.ts
 *
 * The glyphs' metrics are two ranges of real fonts (`tests/fixtures/glyphs.json`: Noto Sans Regular, Source Sans Pro
 * Regular), each glyph given a place in an atlas by its order (`ATLAS_ROW` glyphs a row, `CELL` texels apart): the
 * shaping only copies those places into the quads.
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '../..');

/** The page's types, written here: the shaping is imported by a path the type checker does not follow (the page's
 * modules are checked with the browser's types, the scripts without) */
type Anchor =
  | 'center'
  | 'top'
  | 'bottom'
  | 'left'
  | 'right'
  | 'top-left'
  | 'top-right'
  | 'bottom-left'
  | 'bottom-right';
interface TextPart {
  text: string;
  scale?: number;
  font?: string;
}
interface Glyph {
  width: number;
  height: number;
  left: number;
  top: number;
  advance: number;
  x?: number;
  y?: number;
  page?: number;
}
type Shape = (
  parts: readonly TextPart[],
  glyphsOf: (font: string) => Map<number, Glyph> | undefined,
  options: {
    font: string;
    size: number;
    maxWidth: number;
    lineHeight: number;
    anchor: Anchor;
    offset: [number, number];
  },
) => { quads: number[][]; box: number[]; layout: number[] };

const glyphsModule = '../../packages/typescript/src/cartography/glyphs.ts';
const { shape } = (await import(glyphsModule)) as { shape: Shape };

/** Glyphs in a row of the made-up atlas, and the texels from one to the next */
const ATLAS_ROW = 32;
const CELL = 40;

/** The fonts shaped with, as `glyphs.json` names their ranges */
const FONTS = ['Noto Sans Regular', 'Source Sans Pro Regular'];

interface FixtureGlyph {
  id: number;
  width: number;
  height: number;
  left: number;
  top: number;
  advance: number;
}

const ranges = (
  JSON.parse(readFileSync(join(root, 'tests/fixtures/glyphs.json'), 'utf8')) as { ranges: { glyphs: FixtureGlyph[] }[] }
).ranges;

/** A font's glyphs by code point, each at its place in the atlas (none for a glyph without ink, as the page packs them) */
const fonts = new Map(
  FONTS.map((font, f) => [
    font,
    new Map(
      (ranges[f]?.glyphs ?? []).map((g, i): [number, Glyph] => {
        const placed = g.width > 0 && g.height > 0;

        return [
          g.id,
          {
            width: g.width,
            height: g.height,
            left: g.left,
            top: g.top,
            advance: g.advance,
            ...(placed ? { x: (i % ATLAS_ROW) * CELL, y: Math.floor(i / ATLAS_ROW) * CELL, page: 0 } : {}),
          },
        ];
      }),
    ),
  ]),
);

interface Case {
  name: string;
  parts: TextPart[];
  font: string;
  size: number;
  maxWidth: number;
  lineHeight: number;
  anchor: Anchor;
  offset: [number, number];
}

const ANCHORS: Anchor[] = [
  'center',
  'top',
  'bottom',
  'left',
  'right',
  'top-left',
  'top-right',
  'bottom-left',
  'bottom-right',
];
const base: Omit<Case, 'name' | 'parts'> = {
  font: 'Noto Sans Regular',
  size: 16,
  maxWidth: 10,
  lineHeight: 1.2,
  anchor: 'center',
  offset: [0, 0],
};

const cases: Case[] = [
  { ...base, name: 'one line', parts: [{ text: 'Rue de Rivoli' }] },
  { ...base, name: 'wrapped at its width', parts: [{ text: 'Musée national des arts asiatiques Guimet' }] },
  { ...base, name: 'wrapped narrow', maxWidth: 3, parts: [{ text: 'Place de la Concorde' }] },
  { ...base, name: 'a word longer than the width', maxWidth: 2, parts: [{ text: 'Montparnasse' }] },
  { ...base, name: 'cut at new lines', parts: [{ text: 'Paris\n2e arrondissement' }] },
  { ...base, name: 'a line height', lineHeight: 1.6, parts: [{ text: 'Gare\nde Lyon' }] },
  {
    ...base,
    name: 'parts at their scales and fonts',
    parts: [{ text: 'Paris' }, { text: '\n' }, { text: 'Lutèce', scale: 0.8, font: 'Source Sans Pro Regular' }],
  },
  { ...base, name: 'a larger part on a line', parts: [{ text: 'A ' }, { text: 'Big', scale: 1.5 }, { text: ' word' }] },
  ...ANCHORS.map((anchor) => ({ ...base, name: `anchor ${anchor}`, anchor, parts: [{ text: 'Louvre\nMusée' }] })),
  { ...base, name: 'an offset', offset: [1.5, -0.6], anchor: 'top', parts: [{ text: 'Seine' }] },
  { ...base, name: 'another font and size', font: 'Source Sans Pro Regular', size: 22, parts: [{ text: 'Île' }] },
  { ...base, name: 'glyphs missing', parts: [{ text: 'Tōkyō 東京' }] },
  { ...base, name: 'a font missing', font: 'Unknown Font', parts: [{ text: 'none' }] },
  { ...base, name: 'spaces only', parts: [{ text: '   ' }] },
];

const fixture = {
  generator: 'scripts/test/text-shaping-fixture.ts',
  shaping: 'packages/typescript/src/cartography/glyphs.ts shape (the legacy page shaping)',
  atlas: { row: ATLAS_ROW, cell: CELL },
  cases: cases.map((c) => {
    const { name, parts, ...options } = c;
    const shaped = shape(parts, (font) => fonts.get(font), options);

    return { name, parts, ...options, ...shaped };
  }),
};
const out = join(root, 'tests/fixtures/text-shaping.json');

writeFileSync(out, `${JSON.stringify(fixture, null, 2)}\n`);
console.log(`${out}: ${fixture.cases.length} texts`);
