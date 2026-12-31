/** What is picked in a three.js scene of the map; its renderer needs a GPU, a stand-in draws nothing here */
import { afterAll, expect, mock, test } from 'bun:test';
import * as three from 'three';
import type { CustomLayerInterface } from '../src/layers/custom.ts';
import type { GeoMap } from '../src/map.ts';
import { domGlobals, Frames, setGlobals } from './shared/fakes.ts';

afterAll(setGlobals(domGlobals(new Frames())));

/** What the renderers were told as their layer went */
const ended: string[] = [];

mock.module('three', () => ({
  ...three,
  WebGLRenderer: class {
    domElement = { width: 0, height: 0 };
    setClearColor() {}
    setSize() {}
    setViewport() {}
    clear() {}
    render() {}
    dispose() {
      ended.push('disposed');
    }
    forceContextLoss() {
      ended.push('context lost');
    }
  },
}));

const { addThreeLayer } = await import('../src/three.ts');

test('a sprite, whose size follows the camera, is found under the point', () => {
  const added: CustomLayerInterface[] = [];
  const map = {
    getCanvas: () => ({ clientWidth: 200, clientHeight: 100 }),
    addCustomLayer: (layer: CustomLayerInterface) => added.push(layer),
  };
  const sprite = new three.Sprite();
  const { raycast } = addThreeLayer(map as unknown as GeoMap, {
    scene: new three.Scene().add(sprite),
    anchor: [2, 48],
    renderer: 'webgl',
    renderingMode: '2d',
  });
  // A camera looking down from 10 metres, its view 20 metres wide
  const matrix = new three.OrthographicCamera(-10, 10, 10, -10, -10, 10).projectionMatrix;
  const frame = { width: 200, height: 100, matrixAt: () => Float32Array.from(matrix.elements) };

  added[0]?.onAdd?.(undefined, map as unknown as GeoMap);
  added[0]?.renderCanvas?.(frame as never);
  expect(raycast([100, 50]).map((hit) => hit.object)).toEqual([sprite]);
  expect(raycast([10, 10])).toEqual([]);

  // Removed: its WebGL context given back, of the few a page has
  added[0]?.onRemove?.(undefined, map as unknown as GeoMap);
  expect(ended).toEqual(['disposed', 'context lost']);
});
