/**
 * Lines of sight: from the Aiguille du Midi (3842 m), whether the valley of Chamonix, the summits round it and
 * Courmayeur past the massif are seen (`addLineOfSight`: the scene's depth drawn from the terrace looking at each
 * point), each line green up to the first surface in the way and red past it, on the IGN relief; what each measured
 * (`measure`: seen or not, where the line is stopped). A click draws one more to where it falls.
 */
import { GeoMap } from 'isard';
import { CAMERA, describe, FROM, TARGETS } from '../shared/line-of-sight.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  ...CAMERA,
  basemap: 'ign-ortho',
  terrain: { model: 'ign' },
  projection: 'mercator',
});
const list = element('lines');

/** A line from the terrace to `to`, what it measured listed once the relief there is loaded */
const look = async (name: string, to: Parameters<typeof map.addLineOfSight>[0]['to']) => {
  const line = map.addLineOfSight({ from: FROM, to });
  const item = document.createElement('li');

  item.textContent = `${name}: …`;
  list.append(item);
  item.textContent = describe(name, await line.measure());
};

await Promise.all(TARGETS.map(([name, to]) => look(name, to)));
map.on('click', ({ lonLat }) => {
  if (lonLat) void look(`${lonLat[0].toFixed(4)}, ${lonLat[1].toFixed(4)}`, [lonLat[0], lonLat[1], 0]);
});
