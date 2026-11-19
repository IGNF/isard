/** The scale bar's lengths and the Géoplateforme's geocoding behind the search bar */
import { afterEach, describe, expect, test } from 'bun:test';
import { geoplateformeGeocode } from '../../src/cartography/geoplateforme.ts';
import { lengthLabel, roundLength } from '../../src/ui/scale.ts';

const original = globalThis.fetch;

afterEach(() => {
  globalThis.fetch = original;
});

describe('scale', () => {
  test('a round length: 1, 2 or 5 times a power of ten, at most the length given', () => {
    expect(roundLength(97)).toBe(50);
    expect(roundLength(250)).toBe(200);
    expect(roundLength(1999)).toBe(1000);
    expect(roundLength(0.7)).toBe(0.5);
  });

  test('metres under a kilometre, kilometres from there', () => {
    expect(lengthLabel(500)).toBe('500 m');
    expect(lengthLabel(2000)).toBe('2 km');
  });
});

describe('geoplateformeGeocode', () => {
  test('the places of the completion service, the malformed ones left out', async () => {
    const asked: string[] = [];

    globalThis.fetch = (async (input: string) => {
      asked.push(input);

      return Response.json({
        results: [
          { fulltext: '10 Rue de Rivoli, 75004 Paris', x: 2.357, y: 48.855, kind: 'housenumber' },
          { fulltext: 'Strasbourg', x: 7.75, y: 48.58, kind: 'municipality' },
          { fulltext: 'no position' },
          'not a place',
        ],
      });
    }) as unknown as typeof fetch;

    const places = await geoplateformeGeocode('rue de rivoli', { count: 5 });

    expect(places).toEqual([
      { label: '10 Rue de Rivoli, 75004 Paris', lonLat: [2.357, 48.855], kind: 'address' },
      { label: 'Strasbourg', lonLat: [7.75, 48.58], kind: 'place' },
    ]);
    expect(asked[0]).toContain('text=rue%20de%20rivoli');
    expect(asked[0]).toContain('maximumResponses=5');
  });

  test('under 3 characters: nothing asked', async () => {
    globalThis.fetch = (async () => {
      throw new Error('not asked');
    }) as unknown as typeof fetch;

    expect(await geoplateformeGeocode('ab')).toEqual([]);
  });
});
