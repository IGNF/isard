/**
 * The services' contract (`tests/fixtures/services.json`): each request the SDK makes to the Géoplateforme, answered
 * from the servers' recorded answers, and what it reads of them. The Rust test (`crates/domain/services/tests/answers.rs`)
 * reads the same cases.
 */
import { afterAll, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { geoplateformeGeocode } from '../../src/cartography/geoplateforme.ts';
import { setGlobals } from '../shared/fakes.ts';

const FIXTURES = new URL('../../../../tests/fixtures/', import.meta.url);

interface Place {
  label: string;
  lonLat: [number, number];
  kind: string;
}

const fixture = JSON.parse(readFileSync(new URL('services.json', FIXTURES), 'utf8')) as {
  answers: Record<string, string>;
  missing: string[];
  geocode: { text: string; count: number; url: string | null; places: Place[] }[];
};

/** The URLs asked, in order */
const asked: string[] = [];

/** The recorded answer of a URL: its file, 404 for a request without a result; a request not recorded fails */
const answer = async (input: string | URL): Promise<Response> => {
  const url = String(input);
  const file = fixture.answers[url];

  asked.push(url);
  if (file) return new Response(readFileSync(new URL(`services/${file}`, FIXTURES)));
  if (fixture.missing.includes(url)) return new Response('', { status: 404 });
  throw new Error(`not recorded: ${url}`);
};

const restore = setGlobals({ fetch: answer });

afterAll(restore);

describe('geocoding', () => {
  test.each(fixture.geocode.map((c) => [c.text, c] as const))('%s', async (_, { text, count, url, places }) => {
    asked.length = 0;

    expect(await geoplateformeGeocode(text, { count })).toEqual(places);
    expect(asked).toEqual(url === null ? [] : [url]);
  });
});
