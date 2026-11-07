/**
 * A radar's coverage: from the Croix de Chamrousse (2253 m), where an aircraft flying at an altitude over the valley
 * of Grenoble is seen (green) and where the relief hides it (red), within 40 km (`setViewshed` with `altitude`), on
 * the IGN relief; the altitude chosen in the panel, an aircraft flying up the valley and back at it.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes (the relief set once
 * it is there), the map awaited from it (`ready`).
 */
import { defineIsardMap } from 'isard/element';
import { AIRCRAFT, ALTITUDES, flight, LABEL, MARK, PLAY, PROPELLER, radar, SITE } from '../../shared/coverage.ts';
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
  instances: flight(ALTITUDES[1] ?? 2500),
  altitudeReference: 'sea',
  animation: PROPELLER,
});

/** The coverage at `altitude`, its button pressed */
const cover = (altitude: number) => {
  map.setViewshed(radar(altitude));
  aircraft.setInstances(flight(altitude));
  [...buttons.children].forEach((button) => {
    button.classList.toggle('on', button.textContent === `${altitude} m`);
  });
};

map.setTerrain({ model: 'ign' });
ALTITUDES.forEach((altitude) => {
  const button = document.createElement('button');

  button.type = 'button';
  button.textContent = `${altitude} m`;
  button.addEventListener('click', () => cover(altitude));
  buttons.append(button);
});
cover(ALTITUDES[1] ?? 2500);
map.play(PLAY);
