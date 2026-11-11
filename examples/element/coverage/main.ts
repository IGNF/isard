/**
 * A radar's coverage: from the Croix de Chamrousse (2253 m), where an aircraft flying at an altitude over the valley
 * of Grenoble is seen (green) and where the relief hides it (red), within 40 km (`setViewshed` with `altitude`), on
 * the IGN relief; the altitude chosen in the panel, an aircraft flying up the valley and back at it. Or the volume the
 * radar covers in space (`volume`), seen from farther out.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes (the relief set once
 * it is there), the map awaited from it (`ready`).
 */
import { defineIsardMap } from 'isard/element';
import {
  AIRCRAFT,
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
} from '../../shared/coverage.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;
const buttons = element('altitudes');

// The radar, marked and named on its summit
map.addCircles({ data: SITE, ...MARK });
map.addSymbols({ data: SITE, text: (p) => p.name, ...LABEL });
// The aircraft flying up the valley and back at the altitude shown, above the sea
const aircraft = map.addModels({
  url: AIRCRAFT,
  instances: flight(2500),
  altitudeReference: 'sea',
  animation: PROPELLER,
});

/** The coverage chosen, its button pressed; the camera farther out for the volume, back for an altitude */
let shown: Coverage = 2500;
const cover = (coverage: Coverage) => {
  map.setViewshed(radar(coverage));
  aircraft.setInstances(flight(flightAltitude(coverage)));
  if ((coverage === 'volume') !== (shown === 'volume')) map.easeTo(cameraOf(coverage), 1500);
  shown = coverage;
  [...buttons.children].forEach((button) => {
    button.classList.toggle('on', button.textContent === coverageName(coverage));
  });
};

map.setTerrain({ model: 'ign' });
COVERAGES.forEach((coverage) => {
  const button = document.createElement('button');

  button.type = 'button';
  button.textContent = coverageName(coverage);
  button.addEventListener('click', () => cover(coverage));
  buttons.append(button);
});
cover(2500);
map.play(PLAY);
