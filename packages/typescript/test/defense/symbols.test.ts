/** Military symbols: each code drawn once into the map's icons by the milsymbol handed over, placed by its anchor */
import { describe, expect, test } from 'bun:test';
import type { SymbolOptions } from '../../src/cartography/symbols.api.ts';
import type { Feature } from '../../src/data/features.ts';
import { addMilitarySymbols, type MilitaryHost, type Milsymbol } from '../../src/defense/symbols.ts';

/** A milsymbol drawing 40 × 50 symbols anchored at (20, 30), recording what it drew */
const fakeMilsymbol = () => {
  const drawn: [string, Record<string, unknown>][] = [];
  const milsymbol: Milsymbol = {
    Symbol: class {
      constructor(sidc: string, options: Record<string, unknown>) {
        drawn.push([sidc, options]);
      }
      asCanvas = () => ({ width: 80, height: 100 }) as unknown as HTMLCanvasElement;
      getSize = () => ({ width: 40, height: 50 });
      getAnchor = () => ({ x: 20, y: 30 });
    },
  };

  return { milsymbol, drawn };
};

/** A map recording its images and its symbol layer's options */
const fakeMap = () => {
  const images = new Map<string, unknown>();
  const layers: SymbolOptions<Record<string, unknown>>[] = [];
  const map = {
    addImage: (name: string, _image: unknown, options: unknown) => images.set(name, options),
    hasImage: (name: string) => images.has(name),
    addSymbols: (options: SymbolOptions<Record<string, unknown>>) => {
      layers.push(options);

      return { setData: () => undefined, remove: () => undefined };
    },
  } as unknown as MilitaryHost;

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
  test('each code and its options drawn once, at twice the CSS size, its anchor on the point', () => {
    const { milsymbol, drawn } = fakeMilsymbol();
    const { map, images, layers } = fakeMap();

    addMilitarySymbols(map, {
      milsymbol,
      data: UNITS,
      sidc: (p) => String(p.sidc),
      symbol: (p) => ({ uniqueDesignation: p.name }),
      size: 36,
      height: 120,
    });

    // Two symbols: the third is the first's
    expect(drawn).toEqual([
      ['SFGPUCI----D---', { size: 36, uniqueDesignation: '1' }],
      ['10031000141211000000', { size: 36, uniqueDesignation: '2' }],
    ]);
    expect([...images.values()]).toEqual([{ pixelRatio: 2 }, { pixelRatio: 2 }]);

    const [layer] = layers;
    const icon = layer?.icon;
    const offset = layer?.iconOffset;
    const names = UNITS.map((u, i) => (typeof icon === 'function' ? icon(u.properties, i) : icon));

    expect(names[0]).toBe(names[2]);
    expect(names[0]).not.toBe(names[1]);
    // The icon's center 20 px left of and 30 px below its anchor: shifted so that the anchor is on the point
    expect(typeof offset === 'function' ? offset(UNITS[0]?.properties ?? {}, 0) : offset).toEqual([0, -5]);
    expect(layer?.height).toBe(120);
    expect(layer?.iconOverlap).toBe(false);
  });
});
