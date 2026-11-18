/**
 * Lines of sight: from the Aiguille du Midi (3842 m), whether the valley of Chamonix, the summits round it and
 * Courmayeur past the massif are seen (`addLineOfSight`: the scene's depth drawn from the terrace looking at each
 * point), each line green up to the first surface in the way and red past it, on the IGN relief (over the worldwide
 * Terrain Tiles: Italy beyond the massif) and its orthophotos over Sentinel-2, each point named.
 * What each measured (`measure`: seen or not, where the line is stopped) listed, and the relief under the line picked
 * (the result's `profile`): the ground, the line, the obstacle. A click draws one more to where it falls.
 */
import { GeoMap, geoplateformeWmts, type LineOfSightResult } from 'isard';
import {
  CAMERA,
  describe,
  FROM,
  NAMES,
  profileOf,
  profileSvg,
  SENTINEL,
  TARGETS,
  TERRAIN,
} from '../shared/line-of-sight.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  ...CAMERA,
  basemap: 'none',
  terrain: TERRAIN,
  projection: 'mercator',
});
const [list, name, profile] = [element('lines'), element('name'), element('profile')];

map.addRaster(SENTINEL);
// #region brick: Layers / IGN orthophotos (WMTS)
map.addRaster(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg' }));
// #endregion
map.addSymbols(NAMES);

/** The relief under a line, in the panel */
const show = (title: string, result: LineOfSightResult) => {
  name.textContent = `Under the line to ${title}:`;
  profile.innerHTML = profileSvg(profileOf(result));
};

/** A line from the terrace to `to`, what it measured listed once the relief there is loaded, its profile on a click */
const look = async (title: string, to: Parameters<typeof map.addLineOfSight>[0]['to']) => {
  const line = map.addLineOfSight({ from: FROM, to });
  const item = document.createElement('li');

  item.textContent = `${title}: …`;
  list.append(item);

  const result = await line.measure();

  item.textContent = describe(title, result);
  item.style.cursor = 'pointer';
  item.addEventListener('click', () => show(title, result));

  return [title, result] as const;
};

const [first] = await Promise.all(TARGETS.map(([title, to]) => look(title, to)));

if (first) show(...first);
map.on('click', async ({ lonLat }) => {
  if (lonLat) show(...(await look(`${lonLat[0].toFixed(4)}, ${lonLat[1].toFixed(4)}`, [lonLat[0], lonLat[1], 0])));
});
