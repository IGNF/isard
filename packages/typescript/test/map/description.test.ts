/** A description as JSON holds it: the feature layers' styles and filters as expressions, their data by URL, the
 * layers read from a file waited for, the layers of `create` in their order */
import { afterEach, describe, expect, mock, spyOn, test } from 'bun:test';
import type { Feature, Filter, Styled } from '../../src/data/features.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { GeoMap, create, fetchMock } = await mapHarness();
const { styleValues } = await import('../../src/style/values.ts');

/** A value of a style for one feature, and whether a filter keeps it */
const evaluate = <T, P>(value: Styled<T, P>, properties: P, i: number): T | null =>
  styleValues({ value }, { properties: [properties] }, undefined, i).of(value, 0);
const passes = <P>(filter: Filter<P>, properties: P, i: number): boolean =>
  styleValues({}, { properties: [properties] }, filter, i).keeps(0);
const { Layer } = await import('../../src/layers/layers.ts');
const { setAllowedOrigins, setRequestHeaders } = await import('../../src/util/requests.ts');

/** The harness's answers (the engine's files), kept under the routes of a test */
const passthrough = fetchMock.getMockImplementation();
const routes = new Map<string, () => Response | Promise<Response>>();

fetchMock.mockImplementation(async (url: unknown) => {
  const answer = routes.get(String(url));

  if (answer) return answer();
  if (!passthrough) throw new Error(`no answer for ${String(url)}`);

  return passthrough(url);
});

/** The names of the spied methods, in the order they were first called */
const calledInOrder = (spies: Record<string, { mock: { invocationCallOrder: number[] } }>): string[] =>
  Object.entries(spies)
    .filter(([, spy]) => spy.mock.invocationCallOrder.length > 0)
    .sort(([, a], [, b]) => (a.mock.invocationCallOrder[0] ?? 0) - (b.mock.invocationCallOrder[0] ?? 0))
    .map(([name]) => name);

afterEach(() => {
  mock.restore();
  routes.clear();
});

const river = { kind: 'river', lanes: 2, color: '#3366cc' };
const collection = (n: number) => ({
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
    properties: river,
  })),
});

describe('styles and filters as expressions', () => {
  test("a style's expression of the feature's properties, a function's or a value as before", () => {
    expect(evaluate<string, typeof river>(['get', 'color'], river, 0)).toBe('#3366cc');
    expect(evaluate<number, typeof river>(['*', ['get', 'lanes'], 2], river, 0)).toBe(4);
    expect(evaluate<string, typeof river>(['match', ['get', 'kind'], 'river', '#36c', '#999'], river, 0)).toBe('#36c');
    expect(evaluate((p: typeof river) => p.lanes + 1, river, 0)).toBe(3);
    expect(evaluate('#fff', river, 0)).toBe('#fff');
  });

  test('zoom stops and pairs of numbers are values, not expressions', () => {
    expect(
      evaluate(
        [
          [10, 1.5],
          [15, 5],
        ],
        river,
        0,
      ),
    ).toEqual([
      [10, 1.5],
      [15, 5],
    ]);
    expect(evaluate([4, 2], river, 0)).toEqual([4, 2]);
  });

  test("a filter's expression keeps the features it matches, a predicate as before", () => {
    expect(passes(['==', ['get', 'kind'], 'river'], river, 0)).toBe(true);
    expect(passes(['>', ['get', 'lanes'], 3], river, 0)).toBe(false);
    expect(passes((_p, i) => i === 0, river, 0)).toBe(true);
    expect(passes(['==', ['get', 'kind'], 'river'], undefined, 0)).toBe(false);
  });
});

describe('map.load', () => {
  test("a feature layer's data downloaded from its URL, then the layer added with it", async () => {
    const { map } = await create();

    routes.set('https://data.test/rivers.geojson', () => Response.json(collection(3)));

    const layer = await map.load({ type: 'lines', data: 'https://data.test/rivers.geojson', color: ['get', 'color'] });

    expect(layer instanceof Layer && map.hasLayer(layer)).toBe(true);
  });

  test('a URL answering an error or no GeoJSON rejects, naming it', async () => {
    const { map } = await create();

    routes.set('https://data.test/gone.geojson', () => new Response('', { status: 404 }));
    routes.set('https://data.test/not.geojson', () => Response.json({ hello: 'world' }));

    await expect(map.load({ type: 'circles', data: 'https://data.test/gone.geojson' })).rejects.toThrow(
      'gone.geojson: HTTP 404',
    );
    await expect(map.load({ type: 'fills', data: 'https://data.test/not.geojson' })).rejects.toThrow(
      'no GeoJSON features',
    );
  });

  test("a data's URL asked for with the page's headers, refused out of the allowed origins", async () => {
    const { map } = await create();
    const url = 'https://data.test/private.geojson';

    routes.set(url, () => Response.json(collection(1)));
    setRequestHeaders('https://data.test/', { Authorization: 'Bearer token' });
    await map.load({ type: 'lines', data: url });

    const [, init] = fetchMock.mock.calls.find(([asked]) => asked === url) ?? [];

    expect(new Headers(init?.headers).get('Authorization')).toBe('Bearer token');

    setRequestHeaders('https://data.test/');
    setAllowedOrigins(['https://elsewhere.test'], { onRefused: () => undefined });
    await expect(map.load({ type: 'lines', data: url })).rejects.toThrow('allowed origins');
    setAllowedOrigins();
  });

  test('a style refused with new data: the description before, given again, sets its data back', async () => {
    const { map, engine } = await create();
    const point = (lon: number): Feature[] => [
      { type: 'Feature', properties: {}, geometry: { type: 'Point', coordinates: [lon, 45] } },
    ];
    const described = (lon: number, color: string) => ({
      layers: [{ type: 'circles' as const, data: point(lon), color }],
    });
    const sent = () => engine.args('setCircles').map(([positions]) => positions);

    await map.setSpec(described(1, 'blue'));
    await expect(map.setSpec(described(2, 'nocolor'))).rejects.toThrow('nocolor');
    expect(sent()).toHaveLength(1);
    await map.setSpec(described(1, 'blue'));
    expect(sent()).toHaveLength(2);
  });

  test('an archive read by its add method, waited for', async () => {
    const { map } = await create();
    const tiles = { kind: 'archive' };
    const addPmtiles = spyOn(GeoMap.prototype, 'addPmtiles').mockResolvedValue(tiles as never);

    const loaded: unknown = await map.load({ type: 'pmtiles', url: 'https://data.test/world.pmtiles' });

    expect(loaded).toBe(tiles);
    expect(addPmtiles.mock.calls[0]?.[0]).toMatchObject({ url: 'https://data.test/world.pmtiles' });
  });
});

describe('GeoMap.create with data by URL', () => {
  test('a file read by several layers downloaded once, each given its features', async () => {
    let downloads = 0;

    routes.set('https://data.test/communes.geojson', () => {
      downloads += 1;

      return Response.json(collection(4));
    });

    const { map } = await create({
      layers: [
        { type: 'fills', data: 'https://data.test/communes.geojson' },
        { type: 'lines', data: 'https://data.test/communes.geojson' },
      ],
    });

    expect(downloads).toBe(1);
    expect(map.toSpec().layers?.length).toBe(2);

    await map.setSpec({
      layers: [
        { type: 'lines', data: 'https://data.test/communes.geojson', color: '#fff' },
        { type: 'circles', data: 'https://data.test/communes.geojson' },
        { type: 'symbols', data: 'https://data.test/communes.geojson', text: 'x' },
      ],
    });

    expect(downloads).toBe(2);
  });

  test('its layers in their order though their files arrive in another', async () => {
    const spies = {
      addLines: spyOn(GeoMap.prototype, 'addLines'),
      addRaster: spyOn(GeoMap.prototype, 'addRaster'),
      addCircles: spyOn(GeoMap.prototype, 'addCircles'),
    };

    routes.set('https://data.test/slow.geojson', async () => {
      await Bun.sleep(30);

      return Response.json(collection(1));
    });
    routes.set('https://data.test/fast.geojson', () => Response.json(collection(2)));

    await create({
      layers: [
        { type: 'lines', data: 'https://data.test/slow.geojson' },
        { type: 'raster', url: 'https://tiles.test/{z}/{x}/{y}.png' },
        { type: 'circles', data: 'https://data.test/fast.geojson' },
      ],
    });

    expect(calledInOrder(spies)).toEqual(['addLines', 'addRaster', 'addCircles']);
  });

  test('only the properties an expression names are read, all of them where it computes a name', () => {
    const read: string[] = [];
    const named = {
      which: 'color',
      other: 1,
      get color() {
        read.push('color');

        return 'red';
      },
    };

    expect(evaluate<unknown, typeof named>(['coalesce', ['get', 'missing'], ['get', 'other']], named, 0)).toBe(1);
    expect(evaluate<unknown, typeof named>(['get', 'missing'], named, 0)).toBeNull();
    expect(read).toEqual([]);
    expect(evaluate<string, typeof named>(['get', ['get', 'which']], named, 0)).toBe('red');
    expect(read).toEqual(['color']);
  });
});
