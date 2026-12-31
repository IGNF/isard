/** Military symbols: each code asked once of the provider, its image among the map's, placed by its anchor */
import { describe, expect, test } from 'bun:test';
import type { Feature } from '../../src/data/features.ts';
import type { SymbolOptions } from '../../src/generated/cartography/symbols.ts';
import { addMilitarySymbols, type MilitarySymbolProvider, milsymbolProvider } from '../../src/military.ts';
import '../shared/loaded-engine.ts';

/** A provider drawing 80 × 100 pixel images anchored at (40, 60), none for the code `unknown`, recording what it is
 * asked */
const fakeProvider = () => {
  const asked: [string, number, Record<string, unknown>][] = [];
  const provider: MilitarySymbolProvider = (sidc, size, fields) => {
    asked.push([sidc, size, fields]);

    return sidc === 'unknown'
      ? undefined
      : { width: 80, height: 100, anchorX: 40, anchorY: 60, rgba: new Uint8Array(80 * 100 * 4) };
  };

  return { provider, asked };
};

/** A map recording its images and its symbol layer's options */
const fakeMap = () => {
  const images = new Map<string, unknown>();
  const layers: SymbolOptions<Record<string, unknown>>[] = [];
  const map = {
    addImage: (name: string, _image: unknown, options: unknown) => images.set(name, options),
    removeImage: (name: string) => images.delete(name),
    addSymbols: (options: SymbolOptions<Record<string, unknown>>) => {
      layers.push(options);

      return { setData: () => undefined, remove: () => undefined };
    },
  } as unknown as Parameters<typeof addMilitarySymbols>[0];

  return { map, images, layers };
};

const UNITS: Feature<{ sidc: string; name: string }>[] = [
  {
    type: 'Feature' as const,
    properties: { sidc: 'SFGPUCI----D---', name: '1' },
    geometry: { type: 'Point' as const, coordinates: [5, 45] },
  },
  {
    type: 'Feature' as const,
    properties: { sidc: '10031000141211000000', name: '2' },
    geometry: { type: 'Point' as const, coordinates: [5.1, 45] },
  },
  {
    type: 'Feature' as const,
    properties: { sidc: 'SFGPUCI----D---', name: '1' },
    geometry: { type: 'Point' as const, coordinates: [5.2, 45] },
  },
];

describe('military symbols', () => {
  test('each code and its fields asked once, at twice the CSS size, its anchor on the point', () => {
    const { provider, asked } = fakeProvider();
    const { map, images, layers } = fakeMap();

    const symbols = addMilitarySymbols(map, {
      provider,
      data: UNITS,
      sidc: (p) => String(p.sidc),
      symbol: (p) => ({ uniqueDesignation: p.name }),
      size: 36,
      height: 120,
    });

    // Two symbols: the third is the first's
    expect(asked).toEqual([
      ['SFGPUCI----D---', 72, { uniqueDesignation: '1' }],
      ['10031000141211000000', 72, { uniqueDesignation: '2' }],
    ]);
    expect([...images.values()]).toEqual([{ pixelRatio: 2 }, { pixelRatio: 2 }]);

    const [layer] = layers;
    const icon = layer?.icon;
    const offset = layer?.iconOffset;
    const names = UNITS.map((u, i) => (typeof icon === 'function' ? icon(u.properties, i) : icon));

    expect(names[0]).toBe(names[2]);
    expect(names[0]).not.toBe(names[1]);
    // The image's center level with its anchor and 10 pixels over it: 5 CSS pixels, so that the anchor is on the point
    expect(typeof offset === 'function' ? offset(UNITS[0]?.properties ?? {}, 0) : offset).toEqual([0, -5]);
    expect(layer?.height).toBe(120);
    expect(layer?.iconOverlap).toBe(false);

    // The same data again: nothing asked twice
    symbols.setData(UNITS);
    expect(asked).toHaveLength(2);
    symbols.remove();
  });

  test('a day of units whose field changes: the images of the last ones only, none once removed', async () => {
    const { provider, asked } = fakeProvider();
    const { map, images } = fakeMap();
    const at = (minute: number) =>
      UNITS.slice(0, 1).map((unit) => ({ ...unit, properties: { ...unit.properties, name: String(minute) } }));
    const symbols = addMilitarySymbols(map, {
      provider,
      data: at(0),
      sidc: (p) => String(p.sidc),
      symbol: (p) => ({ speed: p.name }),
    });

    for (let minute = 1; minute < 2_000; minute += 1) {
      symbols.setData(at(minute));
      await Promise.resolve();
      expect(images.size).toBe(1);
    }
    expect(asked).toHaveLength(2_000);
    // Back to a symbol let go: asked again
    symbols.setData(at(0));
    expect(asked).toHaveLength(2_001);
    symbols.remove();
    expect(images.size).toBe(0);
  });

  test('a code the provider does not draw has no icon', () => {
    const { provider, asked } = fakeProvider();
    const { map, images, layers } = fakeMap();
    const unit = { ...UNITS[0], properties: { sidc: 'unknown', name: '?' } } as (typeof UNITS)[number];

    const symbols = addMilitarySymbols(map, { provider, data: [unit], sidc: (p) => String(p.sidc) });
    const icon = layers[0]?.icon;

    expect(typeof icon === 'function' ? icon(unit.properties, 0) : icon).toBe('');
    expect(images.size).toBe(0);
    symbols.setData([unit]);
    expect(asked).toEqual([['unknown', 60, {}]]);
    symbols.remove();
  });

  test('a feature whose code has no value has no symbol, the others are drawn', () => {
    const unnamed = { ...UNITS[0], properties: { name: '?' } } as unknown as (typeof UNITS)[number];
    const numbered = { ...UNITS[0], properties: { sidc: 12, name: '12' } } as unknown as (typeof UNITS)[number];
    const data = [unnamed, ...UNITS.slice(0, 1), numbered];
    const codes: Parameters<typeof addMilitarySymbols<Record<string, unknown>>>[1]['sidc'][] = [
      ['get', 'sidc'],
      ['concat', ['number-format', ['length', ['to-string', ['get', 'sidc']]], {}], ['upcase', ['get', 'sidc']]],
      (p) => p.sidc as string,
    ];

    codes.forEach((sidc, k) => {
      const { provider, asked } = fakeProvider();
      const { map, layers } = fakeMap();
      const symbols = addMilitarySymbols<Record<string, unknown>>(map, { provider, data, sidc });
      const icon = layers[0]?.icon;
      const names = data.map((u, i) => (typeof icon === 'function' ? icon(u.properties, i) : icon));

      // `upcase` takes a text only, as MapLibre's: the code given as a number has no value there
      expect(names.map(Boolean)).toEqual([false, true, k !== 1]);
      expect(asked.map(([code]) => code)).toEqual(k === 1 ? ['15SFGPUCI----D---'] : ['SFGPUCI----D---', '12']);
      symbols.setData(data);
      symbols.remove();
    });
  });

  test('milsymbol as the provider: the symbol at the size asked, its canvas and anchor as they are', () => {
    const drawn: [string, Record<string, unknown>][] = [];
    const pixels = new Uint8ClampedArray(60 * 40 * 4);
    const provider = milsymbolProvider({
      Symbol: class {
        constructor(sidc: string, options: Record<string, unknown>) {
          drawn.push([sidc, options]);
        }
        asCanvas = () =>
          ({ width: 60, height: 40, getContext: () => ({ getImageData: () => ({ data: pixels }) }) }) as never;
        getAnchor = () => ({ x: 30, y: 25 });
      },
    });

    expect(provider('SFGPUCI----D---', 60, { uniqueDesignation: '1' })).toEqual({
      width: 60,
      height: 40,
      anchorX: 30,
      anchorY: 25,
      rgba: pixels,
    });
    expect(drawn).toEqual([['SFGPUCI----D---', { uniqueDesignation: '1', size: 60 }]]);
  });
});
