/** The viewer's own reading of a vector tile: its layers' names, for a style made without one */
import { expect, test } from 'bun:test';
import { tileLayerNames } from './tile-layer-names.ts';

test("a layer's name is read past the features written before it", () => {
  const text = (value: string) => [...new TextEncoder().encode(value)];
  // By hand from the MVT specification 2.1 (tile.layers = 3; layer.name = 1, layer.features = 2, layer.version = 15)
  const layer = [0x12, 3, 0x18, 1, 0, 0x0a, 4, ...text('road'), 0x78, 2];
  const second = [0x0a, 5, ...text('water')];

  expect(tileLayerNames(new Uint8Array([0x1a, layer.length, ...layer, 0x1a, second.length, ...second]))).toEqual([
    'road',
    'water',
  ]);
});
