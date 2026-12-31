/** A change of a feature layer's style that leaves its features' look as it is: its functions are not called again */
import { describe, expect, test } from 'bun:test';
import type { Feature } from '../../src/util/geojson.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

const DATA: Feature<{ size: number }>[] = [1, 2, 3].map((size) => ({
  type: 'Feature',
  geometry: { type: 'Point', coordinates: [2, 48] },
  properties: { size },
}));

/** A layer of circles whose color is a function, its calls counted */
const circles = async () => {
  const { map, engine } = await create();
  const calls = { color: 0 };
  const color = () => {
    calls.color += 1;

    return '#f00';
  };
  const layer = map.addCircles({ data: DATA, color });

  calls.color = 0;

  return { engine, layer, calls, color };
};

describe('a feature layer whose color is a function', () => {
  test('hidden, faded, its zooms changed: only what holds for the whole layer sent', async () => {
    const { engine, layer, calls } = await circles();

    layer.setVisible(false);
    expect(JSON.parse(String(engine.last('restyleLayer')?.[1]))).toEqual({
      opacity: 1,
      minZoom: 0,
      maxZoom: 24,
      visible: false,
    });
    layer.setStyle({ opacity: 0.5, minZoom: 3 });
    expect(JSON.parse(String(engine.last('restyleLayer')?.[1]))).toMatchObject({ opacity: 0.5, minZoom: 3 });
    expect(calls.color).toBe(0);
    expect(engine.args('styleFeatures')).toHaveLength(1);
  });

  test('filtered: the filter alone evaluated, null once there is none', async () => {
    const { engine, layer, calls } = await circles();
    const filter = () => JSON.parse(String(engine.last('restyleLayer')?.[1])).filter;

    layer.setFilter(({ size }) => size > 1);
    expect(filter()).toEqual({ values: [false, true, true] });
    // A filter of the properties: given to the engine before it
    layer.setFilter(['>', ['get', 'size'], 2]);
    expect(filter()).toEqual(['>', ['get', 'size'], 2]);
    expect(engine.args('setFeatureProperties')).toHaveLength(1);
    layer.setFilter(undefined);
    expect(filter()).toBeNull();
    expect(calls.color).toBe(0);
  });

  test('the opacity it has given again: nothing sent, its color not evaluated again', async () => {
    const { engine, layer, calls } = await circles();

    layer.setStyle({ opacity: 0.5 });

    const sent = engine.args('restyleLayer').length;

    layer.setStyle({ opacity: 0.5 });
    expect(engine.args('restyleLayer')).toHaveLength(sent);
    expect(calls.color).toBe(0);
  });

  test('another color, the same function given again, new data: evaluated again', async () => {
    const { engine, layer, calls, color } = await circles();

    layer.setStyle({ radius: 3, visible: true });
    expect(calls.color).toBe(3);
    layer.setStyle({ color });
    expect(calls.color).toBe(6);
    layer.setData(DATA);
    expect(calls.color).toBe(9);
    expect(engine.args('restyleLayer')).toEqual([]);
  });
});
