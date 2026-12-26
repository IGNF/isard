import { describe, expect, test } from 'bun:test';
import { type Icon, Icons, type Pixels, spriteSources } from '../../src/cartography/icons.ts';
import { spriteFile } from '../../src/map/module.api.ts';
import type { Engine } from '../../src/wasm/isard_webgpu.js';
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
  test("a style's sprite: one URL or several with their ids", () => {
    expect(spriteSources('https://s/sprite')).toEqual([{ id: 'default', url: 'https://s/sprite' }]);

    const many = [
      { id: 'default', url: 'https://s/a' },
      { id: 'shields', url: 'https://s/b' },
    ];

    expect(spriteSources(many)).toEqual(many);
    expect(spriteSources(undefined)).toEqual([]);
    expect(spriteSources('')).toEqual([]);
    expect(spriteSources([{ id: 'x' } as never, ...many])).toEqual(many);
  });

  test('the files of a sprite: @2x on a high-density screen, before the query', () => {
    expect(spriteFile('https://s/sprite', 'json', false)).toBe('https://s/sprite.json');
    expect(spriteFile('https://s/sprite', 'png', true)).toBe('https://s/sprite@2x.png');
    expect(spriteFile('https://s/sprite?key=k', 'json', true)).toBe('https://s/sprite@2x.json?key=k');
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

  test("a sprite waits for the map's first engine, then goes whole to each engine; forgotten with its basemap", () => {
    const sent: unknown[][] = [];
    const removed: string[] = [];
    const engine = {
      addSprite: (...sprite: unknown[]) => sent.push(sprite),
      removeSprites: (prefix: string) => removed.push(prefix),
    } as unknown as Engine;
    const icons = new Icons(() => engine);
    const image = { width: 2, height: 1 } as ImageBitmap;
    const index = { a: { x: 0, y: 0, width: 1, height: 1 } };

    const restore = readSheetsAs(new Uint8ClampedArray([255, 0, 0, 255, 0, 255, 0, 255]));

    icons.addSprite('v0/', { id: 'default', index, image });
    expect(sent).toEqual([]);

    icons.attach(engine);
    expect(sent).toEqual([
      ['v0/', 'default', JSON.stringify(index), 2, 1, new Uint8Array([255, 0, 0, 255, 0, 255, 0, 255])],
    ]);

    // Added once the map has an engine: sent at once; a new engine gets both
    icons.addSprite('v1/', { id: 'shields', index, image });
    expect(sent.map((sprite) => sprite[0])).toEqual(['v0/', 'v1/']);
    icons.removeSprites('v0/');
    expect(removed).toEqual(['v0/']);
    icons.attach(engine);
    expect(sent.map((sprite) => sprite[0])).toEqual(['v0/', 'v1/', 'v1/']);
    restore();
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
