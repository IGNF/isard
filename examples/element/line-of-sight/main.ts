/**
 * Lines of sight: from the Aiguille du Midi (3842 m), whether the valley of Chamonix, the summits round it and
 * Courmayeur past the massif are seen (`addLineOfSight`), each line green up to the first surface in the way and red
 * past it, on the IGN relief; what each measured listed (`measure`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes (the relief set once
 * it is there), the map awaited from it (`ready`).
 */
import { defineIsardMap } from 'isard/element';
import { describe, FROM, TARGETS } from '../../shared/line-of-sight.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;
const list = element('lines');

map.setTerrain({ model: 'ign' });
await Promise.all(
  TARGETS.map(async ([name, to]) => {
    const item = document.createElement('li');

    list.append(item);
    item.textContent = describe(name, await map.addLineOfSight({ from: FROM, to }).measure());
  }),
);
