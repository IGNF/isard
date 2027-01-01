import { afterEach, describe, expect, test } from 'bun:test';
import { assetUrl, destroyedEngine } from '../../src/engine-loader.ts';

afterEach(() => {
  delete (globalThis as { isardAssetsUrl?: string }).isardAssetsUrl;
});

describe('assetUrl', () => {
  test('its own option first, then the folder given, then the page’s, else next to the module', () => {
    expect(String(assetUrl('isard_webgpu_bg.wasm', '/x/engine.wasm', 'https://cdn.example.org/isard'))).toBe(
      '/x/engine.wasm',
    );
    expect(String(assetUrl('decoder.worker.js', undefined, 'https://cdn.example.org/isard'))).toBe(
      'https://cdn.example.org/isard/decoder.worker.js',
    );
    (globalThis as { isardAssetsUrl?: string }).isardAssetsUrl = 'https://app.example.org/isard/';
    expect(String(assetUrl('isard_tiles3d_bg.wasm', undefined))).toBe(
      'https://app.example.org/isard/isard_tiles3d_bg.wasm',
    );
    delete (globalThis as { isardAssetsUrl?: string }).isardAssetsUrl;
    expect(String(assetUrl('decoder.page.js', undefined))).toMatch(/\/decoder\.page\.js$/);
  });
});

test('without an engine, what callers read at once is empty, not undefined', () => {
  const engine = destroyedEngine({ center: [0, 0], zoom: 1, pitch: 0, bearing: 0 });

  expect(engine.memory()).toHaveLength(0);
  expect(engine.gpuTimings()).toHaveLength(0);
  expect(engine.stats()).toEqual([]);
  expect(engine.localMatrix(2, 48, 0)).toHaveLength(16);
  expect(engine.metersPerPixel(0, 0)).toBeUndefined();
});

test('while the device is lost, a center that is no position is refused at once, the last one kept', () => {
  const engine = destroyedEngine({ center: [2, 48], zoom: 1, pitch: 0, bearing: 0 });

  expect(() => engine.setCamera({ center: [Number.NaN, 48], zoom: 5 })).toThrow('center');
  expect(engine.camera()).toMatchObject({ center: [2, 48], zoom: 1 });
  engine.setCamera({ center: [3, 47] });
  expect(engine.camera()).toMatchObject({ center: [3, 47], zoom: 1 });
});
