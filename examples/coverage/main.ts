/**
 * A radar's coverage: from the Croix de Chamrousse (2253 m), where an aircraft flying at an altitude over the valley
 * of Grenoble is seen (green) and where the relief hides it (red), within 40 km (`setViewshed` with `altitude`: the
 * plane at that altitude compared with the radar's depths of the scene, as a viewshed compares the ground), on the IGN
 * relief; the altitude chosen in the panel. An aircraft flies up the valley and back at that altitude (a model on a
 * path, `altitudeReference: 'sea'`), the clock played 20 times as fast. Or the volume the radar covers in space
 * (`volume`): a haze within its reach, green where it sees, red where the relief hides it, seen from farther out.
 */
import { GeoMap } from 'isard';
import {
  AIRCRAFT,
  CAMERA,
  COVERAGES,
  type Coverage,
  cameraOf,
  coverageName,
  flight,
  flightAltitude,
  LABEL,
  MARK,
  PLAY,
  PROPELLER,
  radar,
  SITE,
  VOLUME_CAMERA,
} from '../shared/coverage.ts';
import { element } from '../shared/page.ts';

// The page opened on the volume (`#volume`)
const first: Coverage = location.hash === '#volume' ? 'volume' : 2500;
const map = await GeoMap.create(element('map'), {
  ...(first === 'volume' ? VOLUME_CAMERA : CAMERA),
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
  instances: flight(flightAltitude(first)),
  altitudeReference: 'sea',
  animation: PROPELLER,
});
const buttons = element('altitudes');

/** The coverage chosen, its button pressed; the camera farther out for the volume, back for an altitude */
let shown = first;
const cover = (coverage: Coverage) => {
  map.setViewshed(radar(coverage));
  aircraft.setInstances(flight(flightAltitude(coverage)));
  if ((coverage === 'volume') !== (shown === 'volume')) map.easeTo(cameraOf(coverage), 1500);
  shown = coverage;
  [...buttons.children].forEach((button) => {
    button.classList.toggle('on', button.textContent === coverageName(coverage));
  });
};

COVERAGES.forEach((coverage) => {
  const button = document.createElement('button');

  button.type = 'button';
  button.textContent = coverageName(coverage);
  button.addEventListener('click', () => cover(coverage));
  buttons.append(button);
});
cover(first);
map.play(PLAY);
