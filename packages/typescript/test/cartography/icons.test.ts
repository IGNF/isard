import { describe, expect, test } from 'bun:test';
import { type Icon, Icons, type Pixels, spriteFile, spriteName, spriteSources } from '../../src/cartography/icons.ts';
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
    // Its images' names: their own in the default sprite, prefixed in the others
    expect(spriteName('default', 'bus')).toBe('bus');
    expect(spriteName('shields', 'road_2')).toBe('shields:road_2');
  });

  test('the files of a sprite: @2x on a high-density screen, before the query', () => {
    expect(spriteFile('https://s/sprite', 'json', 1)).toBe('https://s/sprite.json');
    expect(spriteFile('https://s/sprite', 'png', 2)).toBe('https://s/sprite@2x.png');
    expect(spriteFile('https://s/sprite?key=k', 'json', 1.5)).toBe('https://s/sprite@2x.json?key=k');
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

  test("a sprite's images read from the sheet once, on first use, each its own pixels", () => {
    const { icons, calls } = recorder();
    let reads = 0;
    const sheet = pixels(8, 8, [255, 0, 0, 255]);

    icons.addSprite(
      'v0/',
      { a: { x: 0, y: 0, width: 4, height: 4 }, b: { x: 4, y: 4, width: 4, height: 2, pixelRatio: 2 } },
      () => {
        reads += 1;

        return sheet;
      },
    );
    expect(reads).toBe(0);

    const version = icons.version;

    expect(icons.get('v0/a')).toMatchObject({ width: 4, pixelRatio: 1 });
    expect(icons.get('v0/b')).toMatchObject({ width: 4, pixelRatio: 2 });
    expect(reads).toBe(1);
    expect(calls).toEqual([
      [4, 4, 64],
      [4, 2, 32],
    ]);
    // Off the sheet: none
    icons.addSprite('v1/', { c: { x: 6, y: 6, width: 4, height: 4 } }, () => sheet);
    expect(icons.get('v1/c')).toBeUndefined();
    // A sprite's images forgotten with it
    icons.remove('v0/', true);
    expect(icons.has('v0/a') || icons.has('v0/b')).toBe(false);
    expect(icons.version).toBeGreaterThan(version);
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
