/** Symbol layers on the page: each feature's style evaluated for the engine, which shapes the labels
 * (`labelFeatures`, tested in `isard_layers::labels::features`); made again when their style changes */
import { describe, expect, spyOn, test } from 'bun:test';
import { Icons } from '../../src/cartography/icons.ts';
import { type Feature, parseColor } from '../../src/data/features.ts';
import { SymbolLayer, type SymbolOptions } from '../../src/generated/cartography/symbols.ts';
import '../shared/loaded-engine.ts';
import { fakeAtlases } from './fake-atlases.ts';

type P = { text: string; icon?: string; runs?: unknown };

/** What the engine was asked to label: the features' labels and the images' index, parsed, and the polygons' rings */
type Asked = {
  features: Record<string, unknown>[];
  ringStart: number[];
  positions: number[];
  images: Record<string, Record<string, unknown>>;
};

/**
 * A layer on an engine that records what it is asked to label and gives a label per feature (an anchor, no quad);
 * `missing`: glyph ranges it lacks the first time. `labelled()` waits for the next labels sent. Its first labels (of
 * no feature) sent before it is given
 */
const layer = async (
  style: Partial<SymbolOptions<P>> = {},
  icons = new Icons(() => fakeAtlases() as never),
  missing = 0,
) => {
  const asked: Asked[] = [];
  const loads: [readonly string[], number[]][] = [];
  /** The map between a GPU lost and the next: its engine makes no label */
  const gpu = { lost: false };
  let lacking = missing;
  let resolve: (anchors: Float64Array) => void = () => {};
  const labels = (features: string, ringStart: Uint32Array, positions: Float64Array, images: string) => {
    if (gpu.lost) return undefined;

    const parsed: Asked = {
      features: JSON.parse(features),
      ringStart: [...ringStart],
      positions: [...positions],
      images: JSON.parse(images),
    };

    asked.push(parsed);

    const lacks = lacking > 0;

    lacking -= 1;

    const count = lacks ? 0 : parsed.features.length;

    return {
      missingFonts: () => (lacks ? ['Noto Sans Regular'] : []),
      missingStarts: () => Uint32Array.of(256),
      anchors: () => new Float64Array(2 * count),
      boxes: () => new Float32Array(),
      styles: () => new Float32Array(),
      quads: () => new Float32Array(),
      paths: () => new Float64Array(),
      free: () => {},
    };
  };
  const engine = new Proxy(
    {},
    {
      get: (_, name) => {
        if (name === 'addSymbols') return () => 1;
        if (name === 'labelFeatures') return labels;
        if (name === 'setSymbols') return (_id: number, anchors: Float64Array) => resolve(anchors);

        return () => undefined;
      },
    },
  );
  const glyphs = {
    load: async (fonts: readonly string[], starts: Uint32Array) => {
      loads.push([fonts, [...starts]]);
    },
  };
  const host = { engine, glyphs, icons, requestRender() {}, detach() {} };
  const symbols = new SymbolLayer<P>(host as never, { data: [], text: (p) => p.text, ...style });
  const labelled = () =>
    new Promise<Float64Array>((r) => {
      resolve = r;
    });

  symbols.attach(engine as never);
  await new Promise((r) => setTimeout(r, 0));

  return { symbols, asked, loads, labelled, gpu, engine: engine as never };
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

/** An image of `w` × `h` pixels */
const image = (w: number, h: number) => ({ width: w, height: h, data: new Uint8Array(w * h * 4).fill(255) });

describe('symbol style', () => {
  test('a new style of the labels makes them again', async () => {
    const { symbols, asked, labelled } = await layer();

    await after(labelled(), () => symbols.setData([point('ab', 1)]));
    await after(labelled(), () => symbols.setStyle({ size: 20 }));
    expect(asked.map((a) => a.features[0]?.size)).toEqual([12, 20]);
    expect(symbols.getStyle().size).toBe(20);
  });

  test("the layer's visibility, opacity and zooms alone do not make the labels again", async () => {
    const { symbols, asked, labelled } = await layer();

    await after(labelled(), () => symbols.setData([point('ab', 1)]));
    symbols.setVisible(false);
    symbols.setStyle({ opacity: 0.5, minZoom: 3 });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(asked.length).toBe(1);
    expect(symbols.getStyle().visible).toBe(false);
    expect(symbols.features()).toEqual([point('ab', 1)]);
  });
});

describe('labels asked of the engine', () => {
  test('each feature its style evaluated and its places; none for one filtered out or with nothing to show', async () => {
    const { symbols, asked, labelled } = await layer({
      text: (p) => (p.text === 'parts' ? [{ text: 'a' }, { text: 'b', scale: 0.5, font: 'Noto Sans Bold' }] : p.text),
      color: 'red',
      filter: (p) => p.text !== 'hidden',
    });
    const polygon: Feature<P> = {
      type: 'Feature',
      properties: { text: 'square' },
      geometry: {
        type: 'Polygon',
        coordinates: [
          [
            [0, 0],
            [2, 0],
            [2, 2],
            [0, 2],
            [0, 0],
          ],
        ],
      },
    };
    const lines: Feature<P> = {
      type: 'Feature',
      properties: { text: 'road' },
      geometry: {
        type: 'MultiLineString',
        coordinates: [
          [
            [0, 0],
            [1, 0],
          ],
        ],
      },
    };

    await after(labelled(), () =>
      symbols.setData([point('parts', 1), point('hidden', 2), point('', 3), polygon, lines]),
    );

    const [first, square, road] = asked[0]?.features ?? [];

    expect(asked[0]?.features.length).toBe(3);
    expect(first).toMatchObject({
      points: [[1, 0]],
      parts: [
        { text: 'a', font: 'Noto Sans Regular' },
        { text: 'b', scale: 0.5, font: 'Noto Sans Bold' },
      ],
      color: 'red',
      alongLine: false,
    });
    expect(first?.icon).toBeUndefined();
    // Its outer ring, flat beside the labels
    const outline = polygon.geometry?.type === 'Polygon' ? (polygon.geometry.coordinates[0] ?? []) : [];

    expect(square).toMatchObject({ rings: [0, 1] });
    expect(asked[0]?.ringStart).toEqual([0, outline.length]);
    expect(asked[0]?.positions).toEqual(outline.flat());
    expect(road).toMatchObject({
      lines: [
        [
          [0, 0],
          [1, 0],
        ],
      ],
    });
  });

  test('the glyph ranges the engine lacks are fetched, then the features labelled again', async () => {
    const { symbols, asked, loads, labelled } = await layer({}, undefined, 1);
    const anchors = await after(labelled(), () => symbols.setData([point('ab', 1)]));

    expect(loads).toEqual([[['Noto Sans Regular'], [256]]]);
    expect(asked.length).toBe(2);
    expect(anchors.length).toBe(2);
  });

  test("an icon's image sent with its place in the atlas once the map has it, turning with the map along a line", async () => {
    const icons = new Icons(() => fakeAtlases() as never);
    const { symbols, asked, labelled } = await layer({ icon: (p) => p.icon ?? '', placement: 'line' }, icons);
    const a = [point('a', 1, 'pin')];

    await after(labelled(), () => symbols.setData(a));
    expect(asked[0]?.features[0]?.icon).toBeUndefined();
    expect(asked[0]?.images).toEqual({});
    icons.add('pin', image(8, 8));
    await after(labelled(), () => symbols.setData(a));
    expect(asked[1]?.features[0]?.icon).toMatchObject({ image: 'pin', withMap: true, fit: 'none' });
    expect(asked[1]?.images.pin).toMatchObject({ x: 1, y: 1, width: 8, height: 8 });
  });

  test('the place of an icon replaced serves again once its labels are made with the new one', async () => {
    const atlases = fakeAtlases();
    const icons = new Icons(() => atlases as never);
    const { symbols, asked, labelled } = await layer({ icon: (p) => p.icon ?? '' }, icons);
    const places = new Set<unknown>();

    for (let change = 0; change < 200; change += 1) {
      icons.add('pin', image(8, 8));
      await after(labelled(), () => symbols.setData([point('a', 1, 'pin')]));
      // What follows the labels sent
      await Promise.resolve();
      places.add(asked.at(-1)?.images.pin?.x);
    }
    expect(places.size).toBe(2);

    // The layer removed, its last icon's place serves too
    const last = asked.at(-1)?.images.pin?.x;

    symbols.remove();
    icons.remove('pin');
    icons.add('a', image(8, 8));
    icons.add('b', image(8, 8));
    expect([icons.get('a')?.x, icons.get('b')?.x]).toContain(last as number);
  });

  test('MapLibre expressions of the properties, one value a feature; a filter expression', async () => {
    const icons = new Icons(() => fakeAtlases() as never);

    icons.add('pin', image(8, 8));

    const { symbols, asked, labelled } = await layer(
      {
        text: ['concat', ['get', 'text'], ' (', ['get', 'icon'], ')'],
        icon: ['get', 'icon'],
        size: ['match', ['get', 'text'], 'a', 20, 14],
        color: ['case', ['==', ['get', 'text'], 'a'], '#ff0000', ['rgb', 0, 0, 255]],
        haloWidth: ['length', ['get', 'text']],
        placement: ['case', ['has', 'icon'], 'line', 'point'],
        offset: ['literal', [1, -2]],
        height: ['*', ['length', ['get', 'icon']], 2],
        filter: ['!=', ['get', 'text'], 'hidden'],
      },
      icons,
    );

    await after(labelled(), () => symbols.setData([point('a', 1, 'pin'), point('hidden', 2), point('bcd', 3)]));

    const labels = asked[0]?.features ?? [];
    const colors = labels.map((l) => parseColor(String(l.color)));

    expect(labels.map((l) => l.points)).toEqual([[[1, 0]], [[3, 0]]]);
    expect(labels.map((l) => (l.parts as { text: string }[]).map((p) => p.text))).toEqual([['a (pin)'], ['bcd ()']]);
    expect(labels.map((l) => l.size)).toEqual([20, 14]);
    expect(colors).toEqual([
      [1, 0, 0, 1],
      [0, 0, 1, 1],
    ]);
    expect(labels.map((l) => [l.haloWidth, l.alongLine, l.offset, l.height])).toEqual([
      [1, true, [1, -2], 6],
      [3, false, [1, -2], 0],
    ]);
    expect(labels.map((l) => (l.icon as { image: string } | undefined)?.image)).toEqual(['pin', undefined]);
    expect(Object.keys(asked[0]?.images ?? {})).toEqual(['pin']);
  });

  test('an expression without a value for one label: null, for the default of the engine', async () => {
    const ranked = { ...point('b', 2), properties: { text: 'b', rank: 3 } };
    const { symbols, asked, labelled } = await layer({ text: ['get', 'text'], size: ['*', ['get', 'rank'], 10] });

    await after(labelled(), () => symbols.setData([point('a', 1), ranked]));

    expect(asked[0]?.features.map((l) => l.size)).toEqual([null, 30]);
  });

  test("a label's runs in a property or in a literal, a run that is not one left out", async () => {
    const runs = [{ text: 'A6' }, null, { text: 'north', scale: 0.5 }];
    const parts = [
      { text: 'A6', font: 'Noto Sans Regular' },
      { text: 'north', scale: 0.5, font: 'Noto Sans Regular' },
    ];
    const road = { ...point('road', 1), properties: { text: 'road', runs } };

    for (const text of [
      ['get', 'runs'],
      ['literal', runs],
    ]) {
      const { symbols, asked, labelled } = await layer({ text });

      await after(labelled(), () => symbols.setData([road]));
      expect(asked[0]?.features.map((l) => l.parts)).toEqual([parts]);
    }
  });

  test('a filter in the former form is not read as one of the values: no operator is warned about', async () => {
    const warn = spyOn(console, 'warn').mockImplementation(() => {});
    const { symbols, asked, labelled } = await layer({
      text: ['upcase', ['get', 'text']],
      filter: ['all', ['!in', 'text', 'hidden']],
    });

    await after(labelled(), () => symbols.setData([point('hidden', 1), point('shown', 2)]));
    expect(asked[0]?.features.map((l) => l.points)).toEqual([[[2, 0]]]);
    expect(warn).not.toHaveBeenCalled();
    warn.mockRestore();
  });

  test('features past the first slice keep their index and their properties', async () => {
    const { symbols, asked, labelled } = await layer({
      text: ['get', 'text'],
      height: (_, i) => i,
    });

    await after(labelled(), () => symbols.setData(Array.from({ length: 300 }, (_, i) => point(`n${i}`, i / 10))));

    const labels = asked.flatMap((a) => a.features);

    expect(labels.length).toBe(300);
    expect(labels.map((l) => [(l.parts as { text: string }[])[0]?.text, l.height])).toEqual(
      Array.from({ length: 300 }, (_, i) => [`n${i}`, i]),
    );
  });
});

describe('labels made again', () => {
  test('data given while the GPU is lost is labelled in the next engine', async () => {
    const { symbols, asked, labelled, gpu, engine } = await layer();

    gpu.lost = true;
    symbols.setData([point('Paris', 2)]);
    await new Promise((r) => setTimeout(r, 0));
    gpu.lost = false;

    // The old labels first, then those of the data
    const sent = labelled().then(() => labelled());

    symbols.attach(engine);
    expect(await sent).toHaveLength(2);
    expect(asked.at(-1)?.features).toHaveLength(1);
  });

  test('an image added after the labels that name it: labelled again, once; another image does nothing', async () => {
    const icons = new Icons(() => fakeAtlases() as never);
    const { symbols, asked, labelled } = await layer({ icon: (p: P) => p.icon ?? '' }, icons);

    await after(labelled(), () => symbols.setData([point('Paris', 2, 'town')]));

    const before = asked.length;

    symbols.imageChanged('river');
    await new Promise((r) => setTimeout(r, 0));
    expect(asked).toHaveLength(before);
    icons.add('town', image(4, 4));
    await after(labelled(), () => {
      symbols.imageChanged('town');
      symbols.imageChanged('town');
    });
    await new Promise((r) => setTimeout(r, 0));
    expect(asked).toHaveLength(before + 1);
    expect(Object.keys(asked.at(-1)?.images ?? {})).toEqual(['town']);
  });
});
