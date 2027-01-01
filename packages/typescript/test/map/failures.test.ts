/** What a map could not load: its `error` event, the console without a listener; the layers left out of `create` */
import { describe, expect, spyOn, test } from 'bun:test';
import type { CircleLayer } from '../../src/generated/data/features.ts';
import type { GeoMapOptions, MapEvents } from '../../src/types.ts';
import type { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create, loseDevice, restoreDevice } = await mapHarness();

const raster = { type: 'raster', url: 'https://t.test/{z}/{x}/{y}.png' } as const;
/** A layer refused: a model's data is given in place, not as a URL */
const refused = { type: 'models', id: 'trees', data: 'https://t.test/tree.glb', instances: [] };

/** Tells a failure as the engine does (`setFailureListener`), then lets the page tell it */
const engineFails = async (engine: FakeEngine, id: number, message: string, url: string) => {
  const listener = engine.last('setFailureListener')?.[0] as (id: number, message: string, url: string) => void;

  listener(id, message, url);
  await Promise.resolve();
};

describe('a failure of a layer', () => {
  test('is an error event with its layer and its URL, a key left out of both', async () => {
    const { map, engine } = await create();
    const layer = map.addRaster(raster);
    const events: MapEvents['error'][] = [];
    const said = spyOn(console, 'error').mockImplementation(() => undefined);

    map.on('error', (event) => events.push(event));
    await engineFails(
      engine,
      layer.id,
      'isard: https://t.test/wmts?LAYER=ortho&apikey=s3cret: HTTP 500',
      'https://t.test/wmts?LAYER=ortho&apikey=s3cret',
    );

    expect(events).toHaveLength(1);
    expect(events[0]?.layer).toBe(layer);
    expect(events[0]?.message).toBe('isard: https://t.test/wmts?LAYER=ortho&apikey=…: HTTP 500');
    expect(events[0]?.error.message).toBe(events[0]?.message);
    expect(events[0]?.url).toBe('https://t.test/wmts?LAYER=ortho&apikey=…');
    expect(said).not.toHaveBeenCalled();
    said.mockRestore();
  });

  test('goes to the console when nobody listens, without the key', async () => {
    const { map, engine } = await create();
    const layer = map.addRaster(raster);
    const said = spyOn(console, 'error').mockImplementation(() => undefined);

    await engineFails(engine, layer.id, 'isard: https://t.test/a?token=s3cret: HTTP 500', '');

    expect(said.mock.calls.map(([error]) => String(error))).toEqual([
      'Error: isard: https://t.test/a?token=…: HTTP 500',
    ]);
    said.mockRestore();
  });

  test('is the relief under id 0; nothing for a layer removed meanwhile', async () => {
    const { map, engine } = await create();
    const layer = map.addRaster(raster);
    const { id } = layer;
    const sources: unknown[] = [];

    map.on('error', ({ source }) => sources.push(source));
    layer.remove();
    await engineFails(engine, id, 'late', '');
    await engineFails(engine, 0, 'no relief', '');
    expect(sources).toEqual(['terrain']);
  });
});

describe('a layer of create that fails', () => {
  test('is left out, the map up with the others, and told to the listener set once the map is there', async () => {
    const { map, engine } = await create({ layers: [raster, refused, raster] } as unknown as GeoMapOptions);
    const events: MapEvents['error'][] = [];

    map.on('error', (event) => events.push(event));
    await Promise.resolve();

    expect(engine.calls.filter(([name]) => name === 'addRaster')).toHaveLength(2);
    expect(engine.calls.some(([name]) => name === 'addModels')).toBe(false);
    expect(events.map(({ id }) => id)).toEqual(['trees']);
    expect(events[0]?.message).toContain('given in place');
  });
});

describe('a hidden layer', () => {
  test('stays hidden in the engine made after a GPU loss, whatever its kind', async () => {
    const { map, engine } = await create();
    const layers = [map.addRaster(raster), map.addCustomLayer({ render: () => undefined })];

    layers.forEach((layer) => {
      layer.setVisible(false);
      expect(engine.last('setLayerVisible')).toEqual([layer.id, false]);
    });
    await loseDevice(map);
    await restoreDevice();

    const next = map.engine as unknown as FakeEngine;

    expect(next).not.toBe(engine);
    expect(next.calls.filter(([name]) => name === 'setLayerVisible').map(([, args]) => args)).toEqual(
      layers.map((layer) => [layer.id, false]),
    );
  });

  test('is hidden from its creation with the option', async () => {
    const { map, engine } = await create();
    const layer = map.addRaster({ url: raster.url, visible: false });

    expect(engine.last('setLayerVisible')).toEqual([layer.id, false]);
    expect(layer.getVisible()).toBe(false);

    const custom = map.addCustomLayer({ render: () => undefined }, { visible: false });

    expect(engine.last('setLayerVisible')).toEqual([custom.id, false]);
    expect(custom.getVisible()).toBe(false);
  });
});

describe('a file that fails late', () => {
  const data = { url: 'https://t.test/missing.geojson', format: 'geojson' as const };
  /** A layer whose file fails once `meanwhile` is done; the failures told */
  const failsAfter = async (meanwhile: (layer: CircleLayer) => void) => {
    const { map } = await create();
    const urls: (string | undefined)[] = [];
    let fail: (error: Error) => void = () => undefined;

    map.on('error', ({ url }) => urls.push(url));
    spyOn(map, 'readFeatures').mockImplementation(
      () =>
        new Promise((_, reject) => {
          fail = reject;
        }),
    );

    const layer = map.addCircles({ data });

    meanwhile(layer);
    fail(new Error('HTTP 404'));
    await new Promise((resolve) => setTimeout(resolve, 0));

    return urls;
  };

  test('is told while the layer waits for it', async () => {
    expect(await failsAfter(() => undefined)).toEqual([data.url]);
  });

  test('is not told once other data replaced it, nor once the layer is removed', async () => {
    expect(await failsAfter((layer) => layer.setData([]))).toEqual([]);
    expect(await failsAfter((layer) => layer.remove())).toEqual([]);
  });

  test('nothing is told of a layer removed, whatever failed', async () => {
    const { map } = await create();
    const layer = map.addRaster(raster);
    const events: unknown[] = [];

    map.on('error', (event) => events.push(event));
    layer.remove();
    map.failed(new Error('late'), { layer });
    expect(events).toEqual([]);
  });
});
