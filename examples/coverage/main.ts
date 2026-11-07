/**
 * A radar's coverage: from the Croix de Chamrousse (2253 m), where an aircraft flying at an altitude over the valley
 * of Grenoble is seen (green) and where the relief hides it (red), within 40 km (`setViewshed` with `altitude`: the
 * plane at that altitude compared with the radar's depths of the scene, as a viewshed compares the ground), on the IGN
 * relief; the altitude chosen in the panel. An aircraft flies up the valley and back at that altitude (a model on a
 * path, `altitudeReference: 'sea'`), the clock played 20 times as fast.
 */
import { GeoMap } from 'isard';
import { AIRCRAFT, ALTITUDES, CAMERA, flight, LABEL, MARK, PLAY, PROPELLER, radar, SITE } from '../shared/coverage.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  ...CAMERA,
  basemap: 'ign-ortho',
  terrain: { model: 'ign' },
  projection: 'mercator',
  time: 0,
});
// The radar, marked and named on its summit
map.addCircles({ data: SITE, ...MARK });
map.addSymbols({ data: SITE, text: (p) => p.name, ...LABEL });
// The aircraft flying up the valley and back at the altitude shown, above the sea
const aircraft = map.addModels({
  url: AIRCRAFT,
  instances: flight(ALTITUDES[1] ?? 2500),
  altitudeReference: 'sea',
  animation: PROPELLER,
});
const buttons = element('altitudes');

/** The coverage at `altitude`, its button pressed */
const cover = (altitude: number) => {
  map.setViewshed(radar(altitude));
  aircraft.setInstances(flight(altitude));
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
map.play(PLAY);
