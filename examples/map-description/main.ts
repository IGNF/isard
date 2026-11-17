/**
 * A map in JSON: the whole map described in one JSON file (shared/map-description.json), made by `GeoMap.create`;
 * a button brings it to another description (`map.setSpec`: only what changed applied), the description shown as the
 * map gives it back (`map.toSpec`).
 */
import { GeoMap } from 'isard';
import { DESCRIPTION, toggled } from '../shared/map-description.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), DESCRIPTION);
const shown = element('description');
const show = () => {
  shown.textContent = JSON.stringify(map.toSpec(), null, 2);
};

show();
map.on('moveend', show);
element('toggle').addEventListener('click', async () => {
  await map.setSpec(toggled(map.toSpec()));
  show();
});
