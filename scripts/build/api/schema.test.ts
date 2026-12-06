/** The JSON Schema of a map's description: a description as the guide writes it valid, its mistakes caught, nothing of
 * the map's objects in it */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import Ajv from 'ajv';
import { mapSchema } from './schema.ts';

const schema = mapSchema();
const validate = new Ajv({ allErrors: true, strict: false }).compile(schema);

const description = {
  $schema: 'https://unpkg.com/isard/dist/map.schema.json',
  center: [2.35, 48.85],
  zoom: 12,
  pitch: 45,
  basemap: 'ign-plan',
  terrain: 'ign',
  layers: [
    { type: 'raster', url: 'https://tiles.test/{z}/{x}/{y}.png', opacity: 0.6 },
    {
      type: 'lines',
      data: 'https://data.test/routes.geojson',
      color: ['match', ['get', 'kind'], 'motorway', '#c0392b', '#7f8c8d'],
      width: [
        [10, 1],
        [16, 6],
      ],
      filter: ['==', ['get', 'open'], true],
    },
    { type: 'pmtiles', url: 'https://data.test/world.pmtiles' },
  ],
  controls: [{ type: 'navigation', position: 'top-right', visualizePitch: true }, { type: 'scale' }],
};

describe('map.schema.json', () => {
  test("a description as the guide writes it is valid: its expressions, its data's URL, its archive", () => {
    expect(validate(description)).toBe(true);
  });

  test("the example's description (examples/shared/map-description.json) is valid", () => {
    const example: unknown = JSON.parse(
      readFileSync(join(import.meta.dir, '../../../examples/shared/map-description.json'), 'utf8'),
    );

    expect(validate(example)).toBe(true);
  });

  test('a layer of no type, an option of no layer, a control in no corner: invalid', () => {
    expect(validate({ layers: [{ type: 'heatmap', data: [] }] })).toBe(false);
    expect(validate({ layers: [{ type: 'raster', url: 'x', colour: 'red' }] })).toBe(false);
    expect(validate({ controls: [{ type: 'scale', position: 'middle' }] })).toBe(false);
    expect(validate({ zoom: 'twelve' })).toBe(false);
  });

  test("nothing of the map's objects: no layer to go under, its order says it", () => {
    const text = JSON.stringify(schema);

    expect(text).not.toContain('#/definitions/Layer"');
    expect(text).not.toContain('#/definitions/RasterLayer"');
    expect(validate({ layers: [{ type: 'raster', url: 'x', before: {} }] })).toBe(false);
  });
});
