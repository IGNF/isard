/**
 * Lines of sight: from the Aiguille du Midi (3842 m), whether the valley of Chamonix, the summits round it and
 * Courmayeur past the massif are seen (`addLineOfSight`), each line green up to the first surface in the way and red
 * past it, on the IGN relief over the worldwide Terrain Tiles and its orthophotos over Sentinel-2, each point named; what each measured listed (`measure`), the relief under the first line
drawn (the result's `profile`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes (the relief set once
 * it is there), the map awaited from it (`ready`).
 */

import { geoplateformeWmts } from 'isard';
import { defineIsardMap } from 'isard/element';
import {
  describe,
  FROM,
  NAMES,
  profileOf,
  profileSvg,
  SENTINEL,
  TARGETS,
  TERRAIN,
} from '../../shared/line-of-sight.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;
const list = element('lines');

map.setTerrain(TERRAIN);
map.addRaster(SENTINEL);
map.addRaster(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg' }));
map.addSymbols(NAMES);

const [first] = await Promise.all(
  TARGETS.map(async ([name, to]) => {
    const item = document.createElement('li');
    const result = await map.addLineOfSight({ from: FROM, to }).measure();

    list.append(item);
    item.textContent = describe(name, result);

    return [name, result] as const;
  }),
);

if (first) {
  element('name').textContent = `Under the line to ${first[0]}:`;
  element('profile').innerHTML = profileSvg(profileOf(first[1]));
}
