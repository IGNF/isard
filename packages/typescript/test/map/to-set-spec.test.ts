/** A map's description given back (`toSpec`) and the map brought to another one (`setSpec`), only what changed applied */
import { afterEach, describe, expect, mock, spyOn, test } from 'bun:test';
import type { FeatureCollection } from '../../src/util/geojson.ts';
import type { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';
import { callsOf } from './engine-calls.ts';

const { GeoMap, create, fetchMock } = await mapHarness();
const ui = await import('isard/ui');
const { widgetsModule } = await import('../../src/map/described-controls.ts');
const { LineLayer } = await import('../../src/generated/data/features.ts');

const passthrough = fetchMock.getMockImplementation();
const routes = new Map<string, () => Response | Promise<Response>>();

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

    await expect(map.setSpec({ body: 'moon' })).rejects.toThrow('keeps its body');
  });

  test("toSpec's description makes the same map again", async () => {
    const { map, engine } = await create({
      sky: false,
      center: [2.35, 48.85],
      time: Date.UTC(2024, 5, 21),
      zoom: 12,
      layers: [raster, { type: 'lines', id: 'rivers', data: line(2), color: ['get', 'color'] }],
    });
    const { map: again, engine: engineAgain } = await create(map.toSpec());

    expect(again.toSpec()).toEqual(map.toSpec());
    // What the description would leave out is missing on both sides above: the engines asked for the same too.
    // `setCamera` is handed the options whole, the camera is compared as the engine keeps it
    const asked = (of: FakeEngine) => callsOf(of).filter((call) => !call.startsWith('setCamera'));

    expect(asked(engine)).toContain('setSky(false)');
    expect(asked(engineAgain)).toEqual(asked(engine));
    expect(again.getCamera()).toEqual(map.getCamera());
    expect(map.getCamera()).toMatchObject({ center: [2.35, 48.85], zoom: 12 });
  });
});

describe('setSpec, files read and descriptions following each other', () => {
  const url = 'https://data.test/rivers.geojson';
  const lines = (n: number) => ({ type: 'lines' as const, id: `rivers-${n}`, data: line(n) });
  const ids = (map: Awaited<ReturnType<typeof create>>['map']) =>
    map.toSpec().layers?.map((l) => ('id' in l ? l.id : undefined));
  /** The line layers on the map */
  const drawn = (map: object) => (Reflect.get(map, 'layers') as object[]).filter((l) => l instanceof LineLayer);

  test('two given without waiting: the map ends as the last says, nothing left of the first', async () => {
    const { map } = await create();
    let answer: (response: Response) => void = () => undefined;

    routes.set(url, () => new Promise<Response>((resolve) => (answer = resolve)));

    const first = map.setSpec({ layers: [{ type: 'lines', id: 'slow', data: url }] });
    const second = map.setSpec({ layers: [lines(1)] });

    await new Promise((resolve) => setTimeout(resolve, 5));
    answer(Response.json(line(1)));
    await Promise.all([first, second]);
    expect(ids(map)).toEqual(['rivers-1']);
    expect(drawn(map)).toHaveLength(1);
  });

  test('a file that cannot be read rejects and leaves the layers as they were; the next description is applied', async () => {
    const { map } = await create({ layers: [lines(1)] });

    routes.set(url, () => new Response('', { status: 404 }));
    await expect(map.setSpec({ layers: [lines(2), { type: 'lines', id: 'gone', data: url }] })).rejects.toThrow('404');
    expect(ids(map)).toEqual(['rivers-1']);
    expect(drawn(map)).toHaveLength(1);
    await map.setSpec({ layers: [lines(3)] });
    expect(ids(map)).toEqual(['rivers-3']);
  });

  test('a change a layer refuses rejects and leaves no layer of the description behind', async () => {
    const { map, engine } = await create();
    const lines = (data: FeatureCollection) => ({ type: 'lines' as const, id: 'roads', data });

    await map.setSpec({ layers: [lines(line(1))] });

    const unknown = {
      ...line(2),
      crs: { type: 'name', properties: { name: 'EPSG:999999' } },
    } as FeatureCollection;

    await expect(map.setSpec({ layers: [lines(unknown), raster] })).rejects.toThrow('unknown CRS');
    // The raster added, then taken off again
    expect(engine.args('removeLayer')).toHaveLength(1);
    await map.setSpec({ layers: [lines(line(1)), raster] });
    expect(map.toSpec().layers).toHaveLength(2);
    expect(engine.args('addRaster')).toHaveLength(2);
  });

  test('a layer added while a description is brought stays', async () => {
    const { map } = await create();

    routes.set(url, () => Response.json(line(1)));

    const brought = map.setSpec({ layers: [{ type: 'lines', id: 'file', data: url }] });

    map.add({ type: 'lines', id: 'mine', data: line(1) } as Parameters<typeof map.add>[0]);
    await brought;
    expect(ids(map)).toEqual(['file', 'mine']);
  });

  test('a quality the description no longer gives is the default again', async () => {
    const { map } = await create();

    await map.setSpec({ quality: 'low' });
    expect(map.toSpec().quality).toBe('low');
    await map.setSpec({});
    expect(map.toSpec().quality ?? 'high').toBe('high');
  });
});

describe("setSpec's controls, `isard/ui` still loading", () => {
  /** `isard/ui` not there yet, until `arrive` (or `fail`) */
  const loading = () => {
    const { promise, resolve, reject } = Promise.withResolvers<typeof ui>();

    widgetsModule.loaded = undefined;
    spyOn(widgetsModule, 'load').mockReturnValue(promise);

    return { arrive: () => resolve(ui), fail: () => reject(new Error('offline')) };
  };
  const scale = [{ type: 'scale' as const }];

  test('said at once by `toSpec`, placed once it is there; the layers do not wait', async () => {
    const { map } = await create();
    const { arrive } = loading();
    const onAdd = spyOn(ui.ScaleControl.prototype, 'onAdd');
    const given = map.setSpec({ controls: scale, layers: [{ type: 'lines', id: 'rivers', data: line(2) }] });

    expect(map.toSpec().controls).toEqual(scale);
    await Bun.sleep(5);
    expect(map.toSpec().layers).toHaveLength(1);
    expect(onAdd).not.toHaveBeenCalled();
    arrive();
    await given;
    expect(onAdd).toHaveBeenCalledTimes(1);
  });

  test('a description given meanwhile decides; the same one waits with the first', async () => {
    const { map } = await create();
    const { arrive } = loading();
    const onAdd = spyOn(ui.ScaleControl.prototype, 'onAdd');
    const [first, none] = [map.setSpec({ controls: scale }), map.setSpec({ controls: [] })];

    await none;

    const [again, same] = [map.setSpec({ controls: scale }), map.setSpec({ controls: scale })];
    const over: string[] = [];

    void same.then(() => over.push('same'));
    await Bun.sleep(5);
    expect(over).toEqual([]);
    arrive();
    await Promise.all([first, again, same]);
    expect(onAdd).toHaveBeenCalledTimes(1);
  });

  test('a load that fails rejects each call that waits for it, and is tried again', async () => {
    const { map } = await create();
    const { fail } = loading();
    const given = [map.setSpec({ controls: scale }), map.setSpec({ controls: scale })];

    fail();
    expect((await Promise.allSettled(given)).map((r) => r.status)).toEqual(['rejected', 'rejected']);
    expect(map.toSpec().controls).toEqual([]);
    await map.setSpec({ controls: [] });

    const { arrive } = loading();

    arrive();
    await map.setSpec({ controls: scale });
    expect(map.toSpec().controls).toEqual(scale);
  });

  test('a control that cannot be made rejects each call that gave it', async () => {
    const { map } = await create();
    const { arrive } = loading();
    const compass = [{ type: 'compass' } as never];
    const given = [map.setSpec({ controls: compass }), map.setSpec({ controls: compass })];

    arrive();
    expect((await Promise.allSettled(given)).map((r) => r.status)).toEqual(['rejected', 'rejected']);
    expect(map.toSpec().controls).toEqual([]);
  });

  test('a control that fails as it is placed too, the description left that of those on the map', async () => {
    const { map } = await create();
    const { arrive } = loading();

    spyOn(ui.ScaleControl.prototype, 'onAdd').mockImplementationOnce(() => {
      throw new Error('no room');
    });

    const given = [map.setSpec({ controls: scale }), map.setSpec({ controls: scale })];

    arrive();
    expect((await Promise.allSettled(given)).map((r) => r.status)).toEqual(['rejected', 'rejected']);
    expect(map.toSpec().controls).toEqual([]);
    await map.setSpec({ controls: scale });
    expect(map.toSpec().controls).toEqual(scale);
  });

  test('a map destroyed meanwhile is given none', async () => {
    const { map } = await create();
    const { arrive } = loading();
    const onAdd = spyOn(ui.ScaleControl.prototype, 'onAdd');
    const given = map.setSpec({ controls: scale });

    map.destroy();
    arrive();
    await given.catch(() => undefined);
    expect(onAdd).not.toHaveBeenCalled();
  });

  test('a control of an unknown type rejects, those there kept', async () => {
    const { map } = await create({ controls: scale });
    const onRemove = spyOn(ui.ScaleControl.prototype, 'onRemove');

    await expect(map.setSpec({ controls: [{ type: 'compass' } as never] })).rejects.toThrow('compass');
    expect(map.toSpec().controls).toEqual(scale);
    expect(onRemove).not.toHaveBeenCalled();
    // The next descriptions are none the worse
    await map.setSpec({ controls: scale });
    await map.setSpec({ controls: [] });
    expect(onRemove).toHaveBeenCalledTimes(1);
  });
});
