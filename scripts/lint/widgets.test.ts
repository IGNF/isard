import { expect, test } from 'bun:test';
import { outOfPlace } from './widgets.ts';

test("a widget imports isard by its name and its own folder, not a file of the map's", () => {
  const text = `import { GeoMap } from 'isard';
import { RAD } from '../helpers.ts';
import { fetchBytes } from '../../../typescript/src/util/requests.ts';
import maplibre from 'maplibre-gl';
import '../../../typescript/src/map.ts';
`;

  expect(outOfPlace('react/Marker.tsx', text)).toEqual([
    '../../../typescript/src/util/requests.ts',
    'maplibre-gl',
    '../../../typescript/src/map.ts',
  ]);
});
