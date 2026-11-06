/**
 * A radar's coverage: from the summit of Chamrousse (2253 m), where an aircraft flying at an altitude over the valley
 * of Grenoble is seen (green) and where the relief hides it (red), within 40 km (`setViewshed` with `altitude`: the
 * plane at that altitude compared with the radar's depths of the scene, as a viewshed compares the ground), on the IGN
 * relief; the altitude chosen in the panel.
 */
import { GeoMap } from 'isard';
import { ALTITUDES, CAMERA, radar } from '../shared/coverage.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  ...CAMERA,
  basemap: 'ign-ortho',
  terrain: { model: 'ign' },
  projection: 'mercator',
});
const buttons = element('altitudes');

/** The coverage at `altitude`, its button pressed */
const cover = (altitude: number) => {
  map.setViewshed(radar(altitude));
  [...buttons.children].forEach((button) => {
    button.classList.toggle('on', button.textContent === `${altitude} m`);
  });
};

ALTITUDES.forEach((altitude) => {
  const button = document.createElement('button');

  button.type = 'button';
  button.textContent = `${altitude} m`;
  button.addEventListener('click', () => cover(altitude));
  buttons.append(button);
});
cover(ALTITUDES[1] ?? 2500);
