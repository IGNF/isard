/**
 * The services' contract (`tests/fixtures/services.json`): each request the SDK makes to the Géoplateforme and to an
 * OGC API service, answered from the servers' recorded answers, and what it reads of them, through the services
 * module. The Rust test (`crates/domain/services/tests/answers.rs`) reads the same cases; `geocode` was written by
 * main's TypeScript before the port, and passed on it.
 */
import { afterAll, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { setRequestHeaders } from '../../src/index.ts';
import {
  type GeocodedPlace,
  geoplateformeElevations,
  geoplateformeGeocode,
  geoplateformeIsochrone,
  geoplateformeReverseGeocode,
  geoplateformeRoute,
  ogcCollections,
  parseWmtsCapabilities,
  type TravelProfile,
} from '../../src/services/services.api.ts';
import { setGlobals } from '../shared/fakes.ts';
import { loadServices } from '../shared/services.ts';

const FIXTURES = new URL('../../../../tests/fixtures/', import.meta.url);

type LonLat = [number, number];

const fixture = JSON.parse(readFileSync(new URL('services.json', FIXTURES), 'utf8')) as {
  answers: Record<string, string>;
  missing: string[];
  geocode: { text: string; count: number; url: string | null; places: GeocodedPlace[] }[];
  reverse: { lonLat: LonLat; count: number; url: string; places: GeocodedPlace[] }[];
  route: {
    start: LonLat;
    end: LonLat;
    profile: TravelProfile;
    optimization: 'fastest' | 'shortest';
    url: string;
    none?: boolean;
    distance: number;
    duration: number;
    points: number;
    first: LonLat;
    last: LonLat;
    bounds: number[];
  }[];
  isochrone: { point: LonLat; value: number; url: string; rings: number[]; first: LonLat }[];
  elevation: { points: LonLat[]; url: string; heights: (number | null)[] }[];
  collections: {
    url: string;
    asked: string;
    ids: string[];
    first: Record<string, unknown> & { crs: number };
  }[];
};

/** The URLs asked, in order, and the headers of each */
const asked: string[] = [];
const headers: Headers[] = [];

/** The recorded answer of a URL: its file, 404 for a request without a result; a request not recorded fails */
const answer = async (input: string | URL, init?: RequestInit): Promise<Response> => {
  const url = String(input);
  const file = fixture.answers[url];

  asked.push(url);
  headers.push(new Headers(init?.headers));
  if (file) return new Response(readFileSync(new URL(`services/${file}`, FIXTURES)));
  if (fixture.missing.includes(url)) return new Response('', { status: 404 });
  throw new Error(`not recorded: ${url}`);
};

await loadServices();

const restore = setGlobals({ fetch: answer });

afterAll(restore);

/** What a call asked */
const asking = async <T>(call: () => Promise<T>): Promise<[T, string[]]> => {
  asked.length = 0;

  const result = await call();

  return [result, [...asked]];
};

describe('geocoding', () => {
  test.each(fixture.geocode.map((c) => [c.text, c] as const))('%s', async (_, { text, count, url, places }) => {
    const [found, urls] = await asking(() => geoplateformeGeocode(text, { count }));

    expect(found).toEqual(places);
    expect(urls).toEqual(url === null ? [] : [url]);
  });

  test('reverse: addresses and points of interest, none at sea', async () => {
    for (const { lonLat, count, url, places } of fixture.reverse) {
      const [found, urls] = await asking(() => geoplateformeReverseGeocode(lonLat, { count }));

      expect(found).toEqual(places);
      expect(urls).toEqual([url]);
    }
  });
});

describe('routing', () => {
  test('routes, undefined where no road joins the places', async () => {
    for (const c of fixture.route) {
      const [route, urls] = await asking(() =>
        geoplateformeRoute(c.start, c.end, { profile: c.profile, optimization: c.optimization }),
      );

      expect(urls).toEqual([c.url]);
      if (c.none) {
        expect(route).toBeUndefined();
        continue;
      }
      expect(route?.distance).toBe(c.distance);
      expect(route?.duration).toBe(c.duration);
      expect(route?.path.length).toBe(c.points);
      expect(route?.path[0]).toEqual(c.first);
      expect(route?.path.at(-1)).toEqual(c.last);
      expect(route?.bounds).toEqual(c.bounds as [number, number, number, number]);
    }
  });

  test('an isochrone', async () => {
    for (const c of fixture.isochrone) {
      const [area, urls] = await asking(() => geoplateformeIsochrone(c.point, c.value));

      expect(urls).toEqual([c.url]);
      expect(area?.polygons[0]?.map((ring) => ring.length)).toEqual(c.rings);
      expect(area?.polygons[0]?.[0]?.[0]).toEqual(c.first);
    }
  });

  test('an unknown profile is an error, nothing asked', async () => {
    const [start, end]: LonLat[] = [
      [2.35, 48.86],
      [2.29, 48.86],
    ];

    asked.length = 0;
    await expect(
      geoplateformeRoute(start as LonLat, end as LonLat, { profile: 'boat' as TravelProfile }),
    ).rejects.toThrow('no profile boat');
    expect(asked).toEqual([]);
  });
});

describe('elevation', () => {
  test('one altitude per point, NaN where there is none', async () => {
    for (const c of fixture.elevation) {
      const [heights, urls] = await asking(() => geoplateformeElevations(c.points.flat()));

      expect(urls).toEqual([c.url]);
      expect([...heights].map((h) => (Number.isNaN(h) ? null : h))).toEqual(c.heights);
    }
  });
});

describe('catalogs', () => {
  test("an OGC API's collections", async () => {
    for (const c of fixture.collections) {
      const [collections, urls] = await asking(() => ogcCollections(c.url));
      const { crs, ...first } = c.first;

      expect(urls).toEqual([c.asked]);
      expect(collections.map((one) => one.id)).toEqual(c.ids);
      expect(collections[0]).toMatchObject(first);
      expect(collections[0]?.crs.length).toBe(crs);
    }
  });

  test("the Géoplateforme's WMTS capabilities", async () => {
    const xml = readFileSync(new URL('services/wmts-capabilities.xml', FIXTURES), 'utf8');
    const { layers, matrixSets } = await parseWmtsCapabilities(xml);

    expect(layers.map((l) => l.identifier)).toEqual([
      'GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93',
      'ORTHOIMAGERY.ORTHOPHOTOS.LOW_RES.CRS84',
    ]);
    expect(layers[0]?.bounds).toEqual([-5.14151, 41.3274, 9.55802, 51.0897]);
    expect(layers[0]?.links[0]?.limits.length).toBe(15);
    expect(matrixSets.map((s) => s.crs)).toEqual(['EPSG:2154', 'IGNF:WGS84G']);
  });
});

describe("the page's request rules", () => {
  test('its headers on the services requests', async () => {
    setRequestHeaders('https://data.geopf.fr/', { 'X-Key': 'k' });
    headers.length = 0;
    await geoplateformeGeocode('rue de rivoli', { count: 5 });
    setRequestHeaders('https://data.geopf.fr/');

    expect(headers[0]?.get('X-Key')).toBe('k');
  });
});
