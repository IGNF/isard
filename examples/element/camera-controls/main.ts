/**
 * Camera controls: the wheel turned off (the page scrolls over the map), the turn twice as fast (`gestures`); at
 * street level (`setFirstPerson`), a free flight on the keyboard: W, A, S, D (Z, Q, S, D on AZERTY), E and Q up and
 * down, Shift faster.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others `options`
 * set before, the map awaited from it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { STREET } from '../../shared/camera-controls.ts';
import { element, mapElement } from '../../shared/page.ts';

const view = mapElement();

view.options = { gestures: { scrollZoom: false, rotateSpeed: 2 } };
defineIsardMap();

const map = await view.ready;
const street = element('street');

street.addEventListener('click', () => {
  const down = !map.getFirstPerson();

  map.setFirstPerson(down ? STREET : undefined);
  street.textContent = down ? 'Back up' : 'Street level';
  map.getCanvas().focus();
});
