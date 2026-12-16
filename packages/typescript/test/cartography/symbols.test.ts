/** Symbol layers: the labels sent to the engine, made again when their style changes */
import { describe, expect, test } from 'bun:test';
import type { Glyph } from '../../src/cartography/glyphs.ts';
import { Icons } from '../../src/cartography/icons.ts';
import { SymbolLayer, type SymbolOptions } from '../../src/cartography/symbols.api.ts';
import type { Feature } from '../../src/data/features.ts';
import { fakeAtlases } from './fake-atlases.ts';

/** Glyphs of every code point but those of `missing`, as a font file would give them */
function fakeGlyphs(missing = new Set<number>()) {
  const map = new Map<number, Glyph>();
  const fill = () => {
    Array.from({ length: 96 }, (_, k) => 32 + k)
      .filter((c) => !missing.has(c))
      .forEach((c) => {
        map.set(c, { width: 10, height: 14, left: 1, top: 12, advance: 12, x: c * 4, y: 0 });
      });
  };

  fill();

  const loads: number[][] = [];

  return {
    version: 1,
    loads,
    load: async (_font: string, codes: Iterable<number>) => {
      loads.push([...codes]);

      return map;
    },
    /** The missing glyphs arrive (a range loaded) */
    arrive(this: { version: number }) {
      missing.clear();
      fill();
      this.version += 1;
    },
  };
}

type P = { text: string; icon?: string };

/** A layer on a recording engine; `sent()` waits for the next labels sent */
const layer = (
  glyphs = fakeGlyphs(),
  style: Partial<SymbolOptions<P>> = {},
  icons = new Icons(() => fakeAtlases() as never),
) => {
  let resolve: (args: unknown[]) => void = () => {};
  const engine = new Proxy(
    {},
    {
      get: (_, name) => {
        if (name === 'addSymbols') return () => 1;
        if (name === 'setSymbols') return (...args: unknown[]) => resolve(args);

        return () => undefined;
      },
    },
  );
  const host = { engine, glyphs, icons, requestRender() {}, detach() {} };
  const symbols = new SymbolLayer<P>(host as never, { data: [], text: (p) => p.text, ...style });
  const next = () =>
    new Promise<[number, Float64Array, Float32Array, Float32Array, Float32Array]>((r) => {
      resolve = r as never;
    });

  symbols.attach(engine as never);

  return { symbols, glyphs, icons, next };
};

/** What `act` sends, `sent` asked for before it */
const after = <T>(sent: Promise<T>, act: () => unknown): Promise<T> => {
  act();

  return sent;
};

const point = (text: string, lon: number, icon?: string): Feature<P> => ({
  type: 'Feature',
  properties: { text, ...(icon ? { icon } : {}) },
  geometry: { type: 'Point', coordinates: [lon, 0] },
});

/** Floats per quad and per label style */
const QUAD = 11;
const LABEL = 39;

/** An image of `w` × `h` pixels */
const image = (w: number, h: number) => ({ width: w, height: h, data: new Uint8Array(w * h * 4).fill(255) });

describe('symbol style', () => {
  test('a new style of the labels shapes them again', async () => {
    const { symbols, glyphs, next } = layer();

    await after(next(), () => symbols.setData([point('ab', 1)]));
    glyphs.loads.length = 0;
    await after(next(), () => symbols.setStyle({ size: 20 }));
    expect(glyphs.loads.length).toBe(1);
    expect(symbols.getStyle().size).toBe(20);
  });

  test("the layer's visibility, opacity and zooms alone do not shape the labels again", async () => {
    const { symbols, glyphs, next } = layer();

    await after(next(), () => symbols.setData([point('ab', 1)]));
    glyphs.loads.length = 0;
    symbols.setVisible(false);
    symbols.setStyle({ opacity: 0.5, minZoom: 3 });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(glyphs.loads.length).toBe(0);
    expect(symbols.getStyle().visible).toBe(false);
    expect(symbols.features()).toEqual([point('ab', 1)]);
  });
});

describe('repeat distance', () => {
  test('each text has a number, the same for the same text, sent with its repeat distance (0 without one)', async () => {
    const { symbols, next } = layer();
    const sent = next();

    symbols.repeatTexts((p) => (p.text === 'c' ? 0 : 125));

    symbols.setData([point('ab', 1), point('c', 2), point('de', 3), point('ab', 4)]);

    const [, , , styles] = await sent;
    const repeats = [0, 1, 2, 3].map((i) => [styles[i * LABEL + 37], styles[i * LABEL + 38]]);

    expect(repeats).toEqual([
      [1, 125],
      [2, 0],
      [3, 125],
      [1, 125],
    ]);
  });
});

describe('icons', () => {
  test('a label with its icon: both flagged, the icon box and scale sent, the icon quads under the glyphs', async () => {
    const icons = new Icons(() => fakeAtlases() as never);

    icons.add('poi', image(20, 10), { pixelRatio: 2 });

    const { symbols, next } = layer(
      fakeGlyphs(),
      {
        icon: (p) => p.icon ?? '',
        iconSize: [
          [10, 1],
          [14, 2],
        ],
      },
      icons,
    );
    const sent = next();

    symbols.setData([point('ab', 1, 'poi'), point('', 2, 'poi'), point('c', 3, 'missing')]);

    const [, anchors, boxes, styles, quads] = await sent;

    // Three labels: with its icon, the icon alone, the text alone (its image is missing)
    expect(anchors.length).toBe(6);
    expect(styles.length).toBe(3 * LABEL);

    const flags = [0, 1, 2].map((i) => styles[i * LABEL + 9]);

    // text 64, icon 128
    expect(flags).toEqual([192, 128, 64]);
    // The icon's box: 10 × 5 CSS pixels at its largest size (2), with 2 px of room
    expect([...styles.slice(20, 24)]).toEqual([-12, -7, 12, 7]);
    // Its scale: half its largest size at zoom 10
    expect([...styles.slice(28, 36)]).toEqual([10, 14, 14, 14, 0.5, 1, 1, 1]);
    // Its color: opaque black by default
    expect([...styles.slice(24, 28)]).toEqual([0, 0, 0, 1]);
    // On the ground by default
    expect(styles[36]).toBe(0);
    // The text box of the icon alone is empty
    expect([...boxes.slice(4, 8)]).toEqual([0, 0, 0, 0]);

    // Two icon quads first (scale -1), then the glyphs (three)
    const kinds = Array.from({ length: Math.ceil(quads.length / QUAD) }, (_, k) => quads[k * QUAD + 9]);

    expect(kinds.map((k) => (k ?? 0) < 0)).toEqual([true, true, false, false, false]);
    expect([quads[0], quads[QUAD]]).toEqual([0, 1]);
  });

  test('an image added later lays the labels missing it out again', async () => {
    const icons = new Icons(() => fakeAtlases() as never);
    const { symbols, next } = layer(fakeGlyphs(), { icon: (p) => p.icon ?? '' }, icons);
    const a = [point('a', 1, 'pin')];

    expect((await after(next(), () => symbols.setData(a)))[3][9]).toBe(64);
    icons.add('pin', image(8, 8));
    expect((await after(next(), () => symbols.setData(a)))[3][9]).toBe(192);
  });

  test('a shield stretched around its text, turning with it along its line; overlaps and optional parts', async () => {
    const icons = new Icons(() => fakeAtlases() as never);

    icons.add('shield', image(10, 10));

    const line: Feature<P> = {
      type: 'Feature',
      properties: { text: 'A6', icon: 'shield' },
      geometry: {
        type: 'LineString',
        coordinates: [
          [0, 0],
          [1, 1],
        ],
      },
    };
    const { symbols, next } = layer(
      fakeGlyphs(),
      {
        icon: (p) => p.icon ?? '',
        placement: 'line',
        iconTextFit: 'both',
        iconTextFitPadding: [1, 2, 1, 2],
        overlap: 'allow',
        iconOverlap: 'ignore',
        iconOptional: true,
        size: 12,
      },
      icons,
    );
    const sent = next();

    symbols.setData([line]);

    const [, , boxes, styles, quads] = await sent;

    // text, icon, text allowed to overlap 1, icon ignored 8, icon optional 32, along its line 256 and 512, upright 1024
    expect(styles[9]).toBe(64 | 128 | 1 | 8 | 32 | 256 | 512 | 1024);
    // A direction
    expect(styles[10] !== 0 || styles[11] !== 0).toBe(true);
    // The icon frames the text (its layout box and the padding): as wide as two advances of 6 px and 4 px of padding
    expect(quads[3]).toBeCloseTo(12 + 4, 6);
    expect(quads[4]).toBeCloseTo(1.2 * 12 + 2, 6);
    // Scaled as the text
    expect([...styles.slice(28, 36)]).toEqual([...styles.slice(12, 20)]);
    expect(boxes.length).toBe(4);
  });

  test('a text alone along a line follows it: the line sent with the label, its middle the anchor', async () => {
    const line: Feature<P> = {
      type: 'Feature',
      properties: { text: 'Rue' },
      geometry: {
        type: 'LineString',
        coordinates: [
          [0, 0],
          [1, 0],
          [1, 1],
        ],
      },
    };
    const { symbols, next } = layer(fakeGlyphs(), { placement: 'line' });
    const sent = next();

    symbols.setData([line]);

    const [, anchors, , styles, , paths] = (await sent) as unknown as [
      number,
      Float64Array,
      Float32Array,
      Float32Array,
      Float32Array,
      Float64Array,
    ];

    // Text, along its line 256, curved 2048
    expect(styles[9]).toBe(64 | 256 | 2048);
    // Four points: the line with its middle put in it, measured in Mercator (where the northward segment is the longer,
    // so the middle on it: the third point), the anchor
    expect([paths[0], paths[1]]).toEqual([4, 2]);
    expect([paths[6], paths[7]]).toEqual([anchors[0], anchors[1]]);
    expect(paths.length).toBe(2 + 4 * 2);
  });

  test('an icon turning with the map at a point takes the east as its direction', async () => {
    const icons = new Icons(() => fakeAtlases() as never);

    icons.add('arrow', image(4, 4));

    const { symbols, next } = layer(
      fakeGlyphs(),
      { icon: 'arrow', iconRotationAlignment: 'map', iconRotate: 90 },
      icons,
    );
    const sent = next();

    symbols.setData([point('', 1)]);

    const [, , , styles, quads] = await sent;

    expect(styles[9]).toBe(128 | 512);
    expect([styles[10], styles[11]]).toEqual([1, 0]);
    expect(quads[10]).toBeCloseTo(Math.PI / 2, 6);
  });
});
