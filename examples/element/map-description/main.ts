/**
 * A map in JSON as a web component: the description (shared/map-description.json) given to `<isard-map>` as its
 * `options`; a button brings it to another description (`map.setSpec`), the description shown as the map gives it back
 * (`map.toSpec`).
 */
import { defineIsardMap } from 'isard/element';
import { DESCRIPTION, toggled } from '../../shared/map-description.ts';
import { element, mapElement } from '../../shared/page.ts';

const view = mapElement();

view.options = DESCRIPTION;
defineIsardMap();

const map = await view.ready;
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
