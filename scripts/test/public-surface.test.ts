import { expect, test } from 'bun:test';
import { differences, recorded, surface } from './public-surface.ts';

test('the package exports what tests/fixtures/public-surface.json records, name by name and type by type', () => {
  // A line per difference; an API change made on purpose is recorded by `bun scripts/test/public-surface.ts`
  expect(differences(recorded(), surface())).toEqual([]);
}, 120_000);

test('a difference names its entry, its name and both types', () => {
  const before = {
    about: '',
    subpaths: ['.'],
    attributes: ['zoom'],
    entries: { isard: { GeoMap: { '': 'class', getZoom: '() => number' }, Point: 'type = [x: number, y: number]' } },
  };
  const after = {
    about: '',
    subpaths: ['.', './new'],
    attributes: [],
    entries: { isard: { GeoMap: { '': 'class', getZoom: '() => string', setZoom: '(zoom: number) => void' } } },
  };

  expect(differences(before, after)).toEqual([
    'subpath ./new: added',
    '<isard-map> attribute zoom: removed',
    'isard: GeoMap.getZoom: was () => number, is () => string',
    'isard: GeoMap.setZoom: added',
    'isard: Point: removed',
  ]);
});
