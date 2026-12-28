/** The views compared with MapLibre stay at their examples' cameras */
import { expect, test } from 'bun:test';
import { join } from 'node:path';
import { collect } from '../docs/example-files.ts';
import { VIEWS } from './maplibre-views.ts';

test.each(Object.entries(VIEWS))("%s is seen from its example's camera", (name, view) => {
  const sources = [...(collect(join(name, 'main.ts'), { skipBinary: true }) ?? [])]
    .filter(([path]) => path.endsWith('.ts'))
    .map(([, text]) => text)
    .join('\n');
  const camera = [...view.center, view.zoom, view.pitch ?? 0, view.bearing ?? 0].filter((value) => value !== 0);

  expect(camera.filter((value) => !new RegExp(`(?<![\\d.-])${value}(?![\\d.])`).test(sources))).toEqual([]);
});
