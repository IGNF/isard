import { afterEach, describe, expect, test } from 'bun:test';
import { type BdTopoBuilding, bdtopoRoofs } from '../../src/cartography/geoplateforme.ts';
import { geoplateformeWfs } from '../../src/generated/services/services.ts';
import { loadServices } from '../shared/services.ts';

await loadServices();

const original = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = original;
});

/** A WFS of `matched` features numbered from 0, answering pages as the Géoplateforme does (5000 at most, or `most`) */
const serve = (matched: number, asked: string[], most = 5000) => {
  globalThis.fetch = (async (requested: URL | string) => {
    const input = new URL(requested);
    const start = Number(input.searchParams.get('STARTINDEX') ?? 0);
    const count = Math.min(Number(input.searchParams.get('COUNT')), most);

    asked.push(`${start}+${count}`);

    const features = Array.from({ length: Math.max(0, Math.min(count, matched - start)) }, (_, i) => ({
      type: 'Feature',
      id: `batiment.${start + i}`,
      properties: {},
      geometry: null,
    }));

    return Response.json({ type: 'FeatureCollection', numberMatched: matched, features });
  }) as unknown as typeof fetch;
};

describe('geoplateformeWfs', () => {
  test('past one page: the others asked together after the first, each feature once', async () => {
    const asked: string[] = [];

    serve(12_345, asked);

    const collection = await geoplateformeWfs('BDTOPO_V3:batiment', [2.33, 48.87, 2.36, 48.89]);

    expect(asked).toEqual(['0+5000', '5000+5000', '10000+2345']);
    expect(collection.features.length).toBe(12_345);
    expect(new Set(collection.features.map((f) => f.id)).size).toBe(12_345);
  });

  test('a server whose limit is below the page asked: its own pages, no feature left out', async () => {
    const asked: string[] = [];

    serve(2500, asked, 1000);
    expect((await geoplateformeWfs('BDTOPO_V3:batiment', [2.33, 48.87, 2.36, 48.89])).features.length).toBe(2500);
    expect(asked).toEqual(['0+1000', '1000+1000', '2000+500']);
  });

  test('one page when it holds them all; at most `count` features', async () => {
    const asked: string[] = [];

    serve(800, asked);
    expect((await geoplateformeWfs('BDTOPO_V3:batiment', [2.33, 48.87, 2.36, 48.89])).features.length).toBe(800);
    expect(asked).toEqual(['0+5000']);
    asked.length = 0;
    serve(20_000, asked);

    const capped = await geoplateformeWfs('BDTOPO_V3:batiment', [2.33, 48.87, 2.36, 48.89], { count: 7000 });

    expect(capped.features.length).toBe(7000);
    expect(asked).toEqual(['0+5000', '5000+2000']);
  });
});

test('a later page that is no feature collection is an error naming its URL', async () => {
  serve(12_345, []);

  const answered = globalThis.fetch;

  globalThis.fetch = (async (url: string) =>
    String(url).includes('STARTINDEX=5000')
      ? new Response('<ExceptionReport>busy</ExceptionReport>')
      : answered(url)) as unknown as typeof fetch;
  await expect(geoplateformeWfs('BDTOPO_V3:batiment', [2.33, 48.87, 2.36, 48.89])).rejects.toThrow(
    /STARTINDEX=5000.*: not a GeoJSON feature collection$/,
  );
});

describe('BD TOPO roofs', () => {
  const { height, roof, roofHeight } = bdtopoRoofs(6);
  const of = <T>(style: unknown, p: BdTopoBuilding): T => (style as (p: BdTopoBuilding) => T)(p);

  test('up to its ridge under a roof from its eaves to its ridge, where the BD TOPO gives it', () => {
    // A house: eaves 7.8 m over its foot, its ridge 9.3 m over its eaves
    const house = {
      hauteur: 7.8,
      altitude_minimale_sol: 51,
      altitude_minimale_toit: 58.8,
      altitude_maximale_toit: 68.1,
    };

    expect(of<number>(height, house)).toBeCloseTo(17.1);
    expect(of<number>(roofHeight, house)).toBeCloseTo(9.3);
    expect(of<string>(roof, house)).toBe('generated');
  });

  test('flat under half a metre; else its eaves, its roof generated within; 6 m without a height', () => {
    const flat = { hauteur: 20, altitude_minimale_toit: 70, altitude_maximale_toit: 70.3 };
    const paris = {
      hauteur: 18.7,
      altitude_minimale_sol: 51.4,
      altitude_minimale_toit: 70.1,
      altitude_maximale_toit: null,
    };

    expect(of<string>(roof, flat)).toBe('flat');
    expect(of<number>(height, paris)).toBeCloseTo(18.7);
    expect(of<number>(roofHeight, paris)).toBeNaN();
    expect(of<string>(roof, paris)).toBe('generated');
    expect(of<number>(height, { hauteur: null })).toBe(6);
  });
});
