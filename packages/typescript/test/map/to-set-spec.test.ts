/** A map's description given back (`toSpec`) and the map brought to another one (`setSpec`), only what changed applied */
import { afterEach, describe, expect, mock, spyOn, test } from 'bun:test';
import type { FeatureCollection } from '../../src/util/geojson.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { GeoMap, create, fetchMock } = await mapHarness();
const { LineLayer } = await import('../../src/data/features.api.ts');

const passthrough = fetchMock.getMockImplementation();
const routes = new Map<string, () => Response>();

fetchMock.mockImplementation(async (url: unknown) => {
  const answer = routes.get(String(url));

  if (answer) return answer();
  if (!passthrough) throw new Error(`no answer for ${String(url)}`);

  return passthrough(url);
});

afterEach(() => {
  mock.restore();
  routes.clear();
});

const line = (n: number): FeatureCollection => ({
  type: 'FeatureCollection',
  features: Array.from({ length: n }, () => ({
    type: 'Feature',
    geometry: {
      type: 'LineString',
      coordinates: [
        [2.3, 48.8],
        [2.4, 48.9],
      ],
    },
    properties: { kind: 'river' },
  })),
});
const raster = { type: 'raster' as const, url: 'https://tiles.test/{z}/{x}/{y}.png', opacity: 0.6 };

describe('toSpec', () => {
  test('the scene and the layers as given, the camera as it stands, the controls', async () => {
    const { map } = await create({
      zoom: 9,
      sky: false,
      layers: [raster, { type: 'lines', id: 'rivers', data: line(2), color: '#36c' }],
      controls: [{ type: 'scale', position: 'bottom-left' }],
    });

    map.setCamera({ zoom: 11 });

    const spec = map.toSpec();

    expect(spec.sky).toBe(false);
    expect(spec.zoom).toBe(11);
    expect(spec.layers?.map((l) => l.type)).toEqual(['raster', 'lines']);
    expect(spec.layers?.[1]).toMatchObject({ id: 'rivers', color: '#36c' });
    expect(spec.controls).toEqual([{ type: 'scale', position: 'bottom-left' }]);
  });

  test('a layer added by map.add or map.load is in it; one removed is not; one added by its own method is not', async () => {
    const { map } = await create();
    const added = map.add({ type: 'lines', data: line(1) });

    await map.load(raster);
    map.addCircles({ data: [] });
    added.remove();

    expect(map.toSpec().layers?.map((l) => l.type)).toEqual(['raster']);
  });
});

describe('setSpec', () => {
  test('a style changed: the same layer restyled, nothing made anew', async () => {
    const { map } = await create({ layers: [{ type: 'lines', id: 'rivers', data: line(2), color: '#36c' }] });
    const setStyle = spyOn(LineLayer.prototype, 'setStyle');
    const setData = spyOn(LineLayer.prototype, 'setData');
    const addLines = spyOn(GeoMap.prototype, 'addLines');

    await map.setSpec({
      ...map.toSpec(),
      layers: [{ type: 'lines', id: 'rivers', data: line(2), color: '#c00' }],
    });

    expect(setStyle.mock.calls).toEqual([[{ color: '#c00' }]]);
    expect(setData).not.toHaveBeenCalled();
    expect(addLines).not.toHaveBeenCalled();
  });

  test("its data's URL changed: the file downloaded, the layer given it", async () => {
    routes.set('https://data.test/a.geojson', () => Response.json(line(1)));
    routes.set('https://data.test/b.geojson', () => Response.json(line(3)));

    const { map } = await create({ layers: [{ type: 'lines', data: 'https://data.test/a.geojson' }] });
    const setData = spyOn(LineLayer.prototype, 'setData');

    await map.setSpec({ ...map.toSpec(), layers: [{ type: 'lines', data: 'https://data.test/b.geojson' }] });

    expect(setData.mock.calls[0]?.[0]).toEqual(line(3));
  });

  test('a layer of another type made anew; one no longer described removed; a new one added; in their order', async () => {
    const { map } = await create({
      layers: [
        { type: 'lines', id: 'a', data: line(1) },
        { type: 'raster', id: 'b', url: 'https://tiles.test/{z}/{x}/{y}.png' },
      ],
    });

    await map.setSpec({
      ...map.toSpec(),
      layers: [
        { type: 'circles', id: 'c', data: [] },
        { type: 'fills', id: 'a', data: [] },
      ],
    });

    const spec = map.toSpec();

    expect(spec.layers?.map((l) => `${l.id}:${l.type}`)).toEqual(['c:circles', 'a:fills']);
  });

  test('data of the same content in a new object: the layer kept as it is; other data given to it', async () => {
    const { map } = await create({ layers: [{ type: 'lines', id: 'rivers', data: line(2) }] });
    const setData = spyOn(LineLayer.prototype, 'setData');

    await map.setSpec({ ...map.toSpec(), layers: [{ type: 'lines', id: 'rivers', data: line(2) }] });
    expect(setData).not.toHaveBeenCalled();
    await map.setSpec({ ...map.toSpec(), layers: [{ type: 'lines', id: 'rivers', data: line(3) }] });
    expect(setData.mock.calls[0]?.[0]).toEqual(line(3));
  });

  test('the layers put in their new order, the engine given it once', async () => {
    const circles = (id: string) => ({ type: 'circles' as const, id, data: [] });
    const { map, engine } = await create({ layers: ['a', 'b', 'c'].map(circles) });
    const sent = engine.args('setLayerOrder').length;
    const ids = (spec = map.toSpec()) => spec.layers?.map((l) => l.id);
    const before = [...engine.order];

    await map.setSpec({ ...map.toSpec(), layers: ['c', 'b', 'a'].map(circles) });

    expect(ids()).toEqual(['c', 'b', 'a']);
    expect(engine.order).toEqual([...before].reverse());
    expect(engine.args('setLayerOrder').length).toBe(sent + 1);
  });

  test('the same description again: nothing done', async () => {
    const { map } = await create({ sky: false, layers: [raster], controls: [{ type: 'scale' }] });
    const setSky = spyOn(GeoMap.prototype, 'setSky');
    const addRaster = spyOn(GeoMap.prototype, 'addRaster');
    const addControl = spyOn(GeoMap.prototype, 'addControl');

    await map.setSpec(JSON.parse(JSON.stringify(map.toSpec())));

    expect(setSky).not.toHaveBeenCalled();
    expect(addRaster).not.toHaveBeenCalled();
    expect(addControl).not.toHaveBeenCalled();
  });

  test("the scene's settings by their setters, the camera moved, the controls replaced", async () => {
    const { map } = await create({ sky: true, zoom: 5, controls: [{ type: 'scale' }] });
    const setSky = spyOn(GeoMap.prototype, 'setSky');
    const setProjection = spyOn(GeoMap.prototype, 'setProjection');
    const removeControl = spyOn(GeoMap.prototype, 'removeControl');

    await map.setSpec({
      ...map.toSpec(),
      sky: false,
      projection: 'mercator',
      zoom: 8,
      controls: [{ type: 'scale', maxWidth: 200 }],
    });

    expect(setSky.mock.calls).toEqual([[false]]);
    expect(setProjection.mock.calls).toEqual([['mercator']]);
    expect(map.getCamera().zoom).toBe(8);
    expect(removeControl).toHaveBeenCalledTimes(1);
    expect(map.toSpec().controls).toEqual([{ type: 'scale', maxWidth: 200 }]);
  });

  test("a background no longer described goes back to the body's: black off the Earth", async () => {
    for (const [body, color] of [
      ['moon', '#000000'],
      ['earth', '#f2f2f0'],
    ] as const) {
      const { map } = await create({ body, background: '#ff0000' });
      const setBackground = spyOn(GeoMap.prototype, 'setBackground');

      await map.setSpec({ body });
      expect(setBackground.mock.calls).toEqual([[color]]);
      setBackground.mockRestore();
    }
  });

  test('another body throws: a map keeps its body', async () => {
    const { map } = await create();

    expect(map.setSpec({ body: 'moon' })).rejects.toThrow('keeps its body');
  });

  test("toSpec's description makes the same map again", async () => {
    const { map } = await create({
      sky: false,
      layers: [raster, { type: 'lines', id: 'rivers', data: line(2), color: ['get', 'color'] }],
    });
    const { map: again } = await create(map.toSpec());

    expect(again.toSpec()).toEqual(map.toSpec());
  });
});
