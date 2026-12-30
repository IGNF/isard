/** A map described in its options: its layers added in order, its controls by their type in their corners */
import { afterEach, describe, expect, mock, spyOn, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { GeoMap, create, fetchMock } = await mapHarness();
const { controlOf, NavigationControl, ScaleControl, SearchControl } = await import('isard/ui');
const { AttributionControl } = await import('../../src/map/attribution-control.ts');

/** The names of the spied methods, in the order they were first called */
const calledInOrder = (spies: Record<string, { mock: { invocationCallOrder: number[] } }>): string[] =>
  Object.entries(spies)
    .filter(([, spy]) => spy.mock.invocationCallOrder.length > 0)
    .sort(([, a], [, b]) => (a.mock.invocationCallOrder[0] ?? 0) - (b.mock.invocationCallOrder[0] ?? 0))
    .map(([name]) => name);

afterEach(() => {
  mock.restore();
});

describe('controlOf', () => {
  test('a control by its type, in the corner given, top right by default and the credits bottom right', () => {
    const navigation = controlOf({ type: 'navigation', visualizePitch: true });
    const scale = controlOf({ type: 'scale', position: 'bottom-left', maxWidth: 120 });

    expect(navigation.control).toBeInstanceOf(NavigationControl);
    expect(navigation.position).toBe('top-right');
    expect(scale.control).toBeInstanceOf(ScaleControl);
    expect(scale.position).toBe('bottom-left');
    expect(controlOf({ type: 'search' }).control).toBeInstanceOf(SearchControl);
    expect(controlOf({ type: 'attribution' }).position).toBe('bottom-right');
  });

  test('an unknown type throws, naming it', () => {
    expect(() => controlOf(JSON.parse('{ "type": "compass" }'))).toThrow('no control of type "compass"');
  });
});

describe('GeoMap.create with a description', () => {
  test('its layers added once the map is made, in their order, by the add method of each type', async () => {
    const spies = { addRaster: spyOn(GeoMap.prototype, 'addRaster'), addLines: spyOn(GeoMap.prototype, 'addLines') };
    await create({
      layers: [
        { type: 'raster', url: 'https://tiles.test/{z}/{x}/{y}.png' },
        { type: 'lines', data: [], color: '#c00' },
      ],
    });

    expect(calledInOrder(spies)).toEqual(['addRaster', 'addLines']);
  });

  test('data given as a URL to a layer that takes none is refused, nothing downloaded', async () => {
    const { map } = await create();
    const spec = JSON.parse('{ "type": "models", "data": "trees.json" }');

    fetchMock.mockClear();
    await expect(map.load(spec)).rejects.toThrow('models layer is given in place');
    expect(fetchMock).not.toHaveBeenCalled();
  });

  test('its controls in their corners; one of the credits takes the place of the default ones', async () => {
    const addControl = spyOn(GeoMap.prototype, 'addControl');

    await create({
      attributionControl: true,
      controls: [
        { type: 'scale', position: 'top-left' },
        { type: 'attribution', position: 'bottom-left', compact: true },
      ],
    });

    const placed = addControl.mock.calls.map(([control, position]) => [control.constructor.name, position]);

    expect(placed).toEqual([
      [ScaleControl.name, 'top-left'],
      [AttributionControl.name, 'bottom-left'],
    ]);
  });

  test('without the credits among its controls, the default ones bottom right', async () => {
    const addControl = spyOn(GeoMap.prototype, 'addControl');

    await create({ attributionControl: true, controls: [{ type: 'scale' }] });

    expect(addControl.mock.calls.map(([control, position]) => [control.constructor.name, position])).toEqual([
      [AttributionControl.name, 'bottom-right'],
      [ScaleControl.name, 'top-right'],
    ]);
  });
});
