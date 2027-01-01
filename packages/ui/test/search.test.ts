/** The search bar on a page: the coordinates typed, the suggestions as the service answers or fails */
import { afterEach, expect, mock, spyOn, test } from 'bun:test';
import { getCrs } from '../../typescript/src/generated/geodesy/geodesy.ts';
import type { GeocodedPlace } from '../../typescript/src/generated/services/services.ts';
import type { FakeElement } from '../../typescript/test/shared/fakes.ts';
import { mapHarness } from '../../typescript/test/shared/map-harness.ts';

const { create } = await mapHarness();
const { SearchControl, typedCoordinates } = await import('../src/search.ts');

const LOOKED_UP_MS = 300;
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

afterEach(() => {
  mock.restore();
});

/** The search bar of a map, its text typed, and the labels it suggests */
const searchBar = async (geocode: (text: string, signal: AbortSignal) => Promise<GeocodedPlace[]>) => {
  const { map } = await create();
  const control = new SearchControl({ geocode });
  const [input, list] = (control.onAdd(map) as unknown as FakeElement).children as [FakeElement, FakeElement];

  Reflect.set(list, 'replaceChildren', (...items: FakeElement[]) => {
    list.children = items;
  });
  Reflect.set(input, 'removeAttribute', (name: string) => input.attributes.delete(name));

  return {
    control,
    input,
    type: (text: string) => {
      Reflect.set(input, 'value', text);
      input.dispatch('input');
    },
    labels: () => list.children.map((item) => item.textContent),
  };
};

test('a place typed as coordinates is suggested though the service fails', async () => {
  spyOn(console, 'warn').mockImplementation(() => undefined);

  const { type, labels } = await searchBar(async () => {
    throw new Error('the service is down');
  });

  type('2.35 48.85');
  await wait(LOOKED_UP_MS);
  expect(labels()).toEqual(['2.35, 48.85']);
});

test('the list closed stays closed: an answer that comes after is not shown', async () => {
  let answer: (places: GeocodedPlace[]) => void = () => undefined;
  const { input, type, labels } = await searchBar(() => new Promise((resolve) => (answer = resolve)));

  type('Paris');
  await wait(LOOKED_UP_MS);
  input.dispatch('keydown', { key: 'Escape' });
  answer([{ label: 'Paris', lonLat: [2.35, 48.85], kind: 'place' }]);
  await wait(0);
  expect(labels()).toEqual([]);
});

test('coordinates typed name their CRS by its code; one of the application has none', () => {
  expect(typedCoordinates('652000 6862000')?.label).toBe('652000 6862000 (Lambert-93)');
  expect(typedCoordinates('452000 5412000', 'EPSG:32631')?.label).toBe('452000 5412000 (EPSG:32631)');
  expect(
    typedCoordinates('652000 6862000', {
      forward: (lonLat) => getCrs('EPSG:2154').forward(lonLat),
      inverse: (xy) => getCrs('EPSG:2154').inverse(xy),
    })?.label,
  ).toBe('652000 6862000');
});

test('two numbers apart by a comma alone are read when it cannot be a decimal one', () => {
  expect(typedCoordinates('2.35,48.85')?.lonLat).toEqual([2.35, 48.85]);
  expect(typedCoordinates('652000,6862000')?.lonLat[0]).toBeCloseTo(2.34, 1);
  expect(typedCoordinates('2,35 48,85')?.lonLat).toEqual([2.35, 48.85]);
  expect(typedCoordinates('48,85')).toBeUndefined();
});
