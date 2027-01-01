import { describe, expect, test } from 'bun:test';
import { decodeSheet, type Icon, Icons, type Pixels } from '../../src/cartography/icons.ts';
import type { Engine, LoadedVectorStyle } from '../../src/generated/wasm/isard_webgpu.js';
import { setGlobals } from '../shared/fakes.ts';
import { fakeAtlases } from './fake-atlases.ts';

/** An image of `w` × `h` pixels, each of one color */
const pixels = (w: number, h: number, rgba: [number, number, number, number]): Pixels => {
  const data = new Uint8Array(w * h * 4);

  for (let i = 0; i < w * h; i += 1) data.set(rgba, i * 4);

  return { width: w, height: h, data };
};

/** Icons on an engine recording the icons given to its atlas (their width, height and bytes) */
const recorder = (width?: number) => {
  const calls: number[][] = [];
  const atlases = fakeAtlases(width);
  const engine = {
    addIcon: (w: number, h: number, rgba: Uint8Array) => {
      calls.push([w, h, rgba.length]);

      return atlases.addIcon(w);
    },
    removeIcon: atlases.removeIcon,
  } as unknown as Engine;

  return { icons: new Icons(() => engine), calls };
};

/** Stands in for the canvas a sheet is read back through: every image read gives `data`. Returns how to put the real
 * one back */
const readSheetsAs = (data: Uint8ClampedArray): (() => void) => {
  const real = globalThis.OffscreenCanvas;

  globalThis.OffscreenCanvas = class {
    getContext() {
      return {
        drawImage: () => undefined,
        getImageData: (_x: number, _y: number, width: number, height: number) => ({ width, height, data }),
      };
    }
  } as never;

  return () => {
    globalThis.OffscreenCanvas = real;
  };
};

describe('sprites', () => {
  test("a sprite's sheet decoded by the browser, its pixels read back, its bitmap closed", async () => {
    const data = new Uint8ClampedArray([255, 0, 0, 255, 0, 255, 0, 255]);
    const restoreSheets = readSheetsAs(data);
    let closed = 0;
    const restore = setGlobals({
      createImageBitmap: async () => ({
        width: 2,
        height: 1,
        close: () => {
          closed += 1;
        },
      }),
    });

    const sheet = await decodeSheet(new Uint8Array(3));

    expect(sheet).toEqual({ width: 2, height: 1, data: new Uint8Array(data) });
    // A view, which the engine copies once: not a copy already
    expect(sheet?.data.buffer).toBe(data.buffer);
    expect(closed).toBe(1);
    restore();
    restoreSheets();
  });
});

describe('icon atlas', () => {
  test('an icon given to the engine on first use, its place kept', () => {
    const { icons, calls } = recorder();

    icons.add('half', pixels(4, 2, [200, 100, 50, 128]), { pixelRatio: 2, sdf: true });
    expect(icons.has('half')).toBe(true);
    expect(calls).toEqual([]);

    const half = icons.get('half');

    expect(half).toMatchObject({ x: 1, y: 1, width: 4, height: 2, pixelRatio: 2, sdf: true });
    expect(calls).toEqual([[4, 2, 4 * 2 * 4]]);
    // The same icon again: not given again
    expect(icons.get('half')).toBe(half as Icon);
    expect(calls.length).toBe(1);
    expect(icons.get('none')).toBeUndefined();
  });

  test("a style's sprites wait for the map's first engine, then go to each engine; forgotten with its basemap", () => {
    const sent: unknown[][] = [];
    const removed: string[] = [];
    const engine = {
      addSprites: (...sprites: unknown[]) => sent.push(sprites),
      removeSprites: (prefix: string) => removed.push(prefix),
    } as unknown as Engine;
    const icons = new Icons(() => engine);
    const [basemap, roads] = [{} as LoadedVectorStyle, {} as LoadedVectorStyle];

    icons.addSprites('v0/', basemap);
    expect(sent).toEqual([]);

    icons.attach(engine);
    expect(sent).toEqual([['v0/', basemap]]);

    // Added once the map has an engine: sent at once; a new engine gets both
    icons.addSprites('v1/', roads);
    expect(sent.map(([prefix]) => prefix)).toEqual(['v0/', 'v1/']);
    icons.removeSprites('v0/');
    expect(removed).toEqual(['v0/']);
    icons.attach(engine);
    expect(sent.map(([prefix]) => prefix)).toEqual(['v0/', 'v1/', 'v1/']);
  });

  test('an image replaced or removed thousands of times takes no more than two places', () => {
    const { icons } = recorder();
    const places = new Set<number>();
    let drawn: Icon | undefined;

    for (let change = 0; change < 5_000; change += 1) {
      // Under the same name, or as another image
      const name = change % 2 === 0 ? 'unit' : `unit ${change}`;

      icons.add(name, pixels(8, 8, [change % 256, 0, 0, 255]));

      const icon = icons.get(name) as Icon;

      icons.hold(icon);
      // The labels are made again with the new icon, then the old one's go
      if (drawn) icons.letGo(drawn);
      drawn = icon;
      places.add(icon.x);
      icons.remove(name);
    }
    expect(places.size).toBeLessThanOrEqual(2);
  });

  test('the place of an image removed stays its own while labels draw it', () => {
    const { icons } = recorder();

    icons.add('a', pixels(8, 8, [1, 0, 0, 255]));

    const a = icons.get('a') as Icon;

    // Two layers draw it
    icons.hold(a);
    icons.hold(a);
    icons.remove('a');
    icons.add('b', pixels(8, 8, [2, 0, 0, 255]));
    expect(icons.get('b')?.x).not.toBe(a.x);
    icons.letGo(a);
    icons.add('c', pixels(8, 8, [3, 0, 0, 255]));
    expect(icons.get('c')?.x).not.toBe(a.x);
    icons.letGo(a);
    icons.add('d', pixels(8, 8, [4, 0, 0, 255]));
    expect(icons.get('d')?.x).toBe(a.x);
  });

  test('an icon the atlas had no place for is tried again once a place is given back', () => {
    let room = 1;
    const engine = {
      addIcon: () => (room-- > 0 ? Uint32Array.of(1, 1) : new Uint32Array()),
      removeIcon: () => {
        room = 1;

        return true;
      },
    } as unknown as Engine;
    const icons = new Icons(() => engine);
    const warn = console.warn;

    console.warn = () => undefined;
    icons.add('a', pixels(8, 8, [1, 0, 0, 255]));
    icons.add('b', pixels(8, 8, [2, 0, 0, 255]));
    expect(icons.get('a')).toBeDefined();
    expect(icons.get('b')).toBeUndefined();
    icons.remove('a');
    expect(icons.get('b')).toMatchObject({ x: 1, y: 1 });
    console.warn = warn;
  });

  test('an icon the atlas has no place for: none, said once', () => {
    const { icons } = recorder(100);
    const warn = console.warn;
    const warnings: unknown[] = [];

    console.warn = (...args: unknown[]) => warnings.push(args);
    icons.add('huge', pixels(200, 10, [0, 0, 0, 255]));
    icons.add('wide', pixels(300, 10, [0, 0, 0, 255]));
    expect(icons.get('huge')).toBeUndefined();
    expect(icons.get('wide')).toBeUndefined();
    console.warn = warn;
    expect(warnings.length).toBe(1);
  });

  test('without an engine (after a GPU loss): the icon given on its next use', () => {
    let engine: Engine | undefined;
    const icons = new Icons(() => engine ?? ({ addIcon: () => undefined } as unknown as Engine));

    icons.add('a', pixels(2, 2, [0, 0, 0, 255]));
    expect(icons.get('a')).toBeUndefined();
    engine = { addIcon: () => Uint32Array.of(5, 6) } as unknown as Engine;
    expect(icons.get('a')).toMatchObject({ x: 5, y: 6 });
  });
});
