import { describe, expect, test } from 'bun:test';
import { codes, type Glyph, Glyphs, shape } from '../../src/cartography/glyphs.ts';
import type { Engine } from '../../src/wasm/isard_webgpu.js';
import { fakeAtlases } from './fake-atlases.ts';

const glyph = (x: number): Glyph => ({ width: 10, height: 12, left: 1, top: 10, advance: 12, x, y: 0 });
const glyphs = new Map<number, Glyph>([...'abc'].map((ch, i) => [ch.codePointAt(0) ?? 0, glyph(i * 20)]));
glyphs.set(32, { width: 0, height: 0, left: 0, top: 0, advance: 6 });
const options = {
  font: 'f',
  size: 24,
  maxWidth: 10,
  lineHeight: 1.2,
  anchor: 'center' as const,
  offset: [0, 0] as [number, number],
};

describe('glyphs', () => {
  test('codes', () => {
    expect([...codes([{ text: 'aba' }, { text: 'c' }])]).toEqual([97, 98, 99]);
  });

  test('shape: one quad per drawn glyph, centered on the anchor', () => {
    const { quads, box } = shape([{ text: 'ab c' }], () => glyphs, options);

    expect(quads.length).toBe(3);
    expect(box[0]).toBeCloseTo(-box[2], 6);
    expect(box[1]).toBeCloseTo(-box[3], 6);
  });

  test('shape: explicit and wrapped lines go down', () => {
    const one = shape([{ text: 'ab' }], () => glyphs, options);
    const two = shape([{ text: 'a\nb' }], () => glyphs, options);

    expect(two.box[3] - two.box[1]).toBeGreaterThan(one.box[3] - one.box[1]);

    const wrapped = shape([{ text: 'aaaa bbbb' }], () => glyphs, { ...options, maxWidth: 2 });

    expect(new Set(wrapped.quads.map((q) => q[1])).size).toBe(2);
  });

  test('shape: anchors and missing glyphs', () => {
    const left = shape([{ text: 'a' }], () => glyphs, { ...options, anchor: 'left' });

    expect(left.box[0]).toBeCloseTo(0, 6);
    expect(shape([{ text: 'zz' }], () => glyphs, options)).toEqual({
      quads: [],
      box: [0, 0, 0, 0],
      layout: [0, 0, 0, 0],
    });
  });

  test('shape: the layout box spans the advances and the line height, centered on the ink', () => {
    // Two glyphs of 12 px advance at 24 px: 24 px across; one line of 1.2 em: 28.8 px down
    const { box, layout } = shape([{ text: 'ab' }], () => glyphs, options);

    expect(layout[2] - layout[0]).toBeCloseTo(24, 6);
    expect(layout[3] - layout[1]).toBeCloseTo(28.8, 6);
    expect((layout[1] + layout[3]) / 2).toBeCloseTo((box[1] + box[3]) / 2, 6);
    expect((layout[0] + layout[2]) / 2).toBeCloseTo(0, 6);

    // Two lines: twice as tall; at half the size, half as large
    const two = shape([{ text: 'a\nb' }], () => glyphs, options);

    expect(two.layout[3] - two.layout[1]).toBeCloseTo(57.6, 6);

    const small = shape([{ text: 'ab' }], () => glyphs, { ...options, size: 12 });

    expect(small.layout[2] - small.layout[0]).toBeCloseTo(12, 6);
  });
});

/** A protobuf varint */
const varint = (n: number): number[] => {
  const out: number[] = [];
  let v = n;

  while (v >= 0x80) {
    out.push((v & 0x7f) | 0x80);
    v = Math.floor(v / 128);
  }
  out.push(v);

  return out;
};

/** A length-delimited field */
const field = (tag: number, bytes: number[]) => [...varint((tag << 3) | 2), ...varint(bytes.length), ...bytes];
const number = (tag: number, n: number) => [...varint(tag << 3), ...varint(n)];

/** A glyph range file: `count` glyphs of `side` × `side` px from code point `first` */
const rangeFile = (first: number, count: number, side: number): ArrayBuffer => {
  const glyphs = Array.from({ length: count }, (_, i) => {
    const bitmap = new Array<number>((side + 6) * (side + 6)).fill(i + 1);

    return field(
      3,
      [
        number(1, first + i),
        field(2, bitmap),
        number(3, side),
        number(4, side),
        number(5, 0),
        number(6, 0),
        number(7, side),
      ].flat(),
    );
  }).flat();

  return new Uint8Array(field(1, glyphs)).buffer;
};

describe('glyph atlas', () => {
  test("a range's glyphs given to the engine in one call, each with its code point, their places kept", async () => {
    const calls: [string[], number[], number][] = [];
    const atlases = fakeAtlases();
    const engine = {
      addGlyphs: (fonts: string[], glyphs: Uint32Array, bitmaps: Uint8Array) => {
        calls.push([fonts, [...glyphs], bitmaps.length]);

        return atlases.addGlyphs(fonts, glyphs);
      },
    } as unknown as Engine;
    const original = globalThis.fetch;

    // Three 100 px glyphs (106 px bitmaps)
    globalThis.fetch = (async () => new Response(rangeFile(0, 3, 100))) as unknown as typeof fetch;
    try {
      const atlas = new Glyphs(() => engine, '{fontstack}/{range}');
      const glyphs = await atlas.load('f', [0, 1, 2]);

      expect(calls).toEqual([[['f'], [0, 0, 106, 106, 0, 1, 106, 106, 0, 2, 106, 106], 3 * 106 * 106]]);
      expect([...glyphs.values()].map((g) => [g.x, g.y])).toEqual([
        [1, 1],
        [108, 1],
        [215, 1],
      ]);
      // Loaded: not given again
      await atlas.load('f', [1]);
      expect(calls.length).toBe(1);
    } finally {
      globalThis.fetch = original;
    }
  });

  test('without an engine (after a GPU loss): the range loaded again on its next use', async () => {
    let engine: Engine = { addGlyphs: () => undefined } as unknown as Engine;
    const original = globalThis.fetch;

    globalThis.fetch = (async () => new Response(rangeFile(0, 1, 10))) as unknown as typeof fetch;
    try {
      const atlas = new Glyphs(() => engine, '{fontstack}/{range}');

      expect((await atlas.load('f', [0])).size).toBe(0);
      engine = { addGlyphs: () => Int32Array.of(7, 9) } as unknown as Engine;
      expect((await atlas.load('f', [0])).get(0)).toMatchObject({ x: 7, y: 9 });
    } finally {
      globalThis.fetch = original;
    }
  });
});
