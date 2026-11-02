/**
 * Wind over France: the wind 10 m above the ground from Météo-France's AROME, its run of 24 October 2026 at 15:00 UTC
 * every 3 hours to 21:00, every 0.025° (about 2.5 km), cut to France from the model's GRIB2 file and packed with CCSDS
 * as Météo-France packs it, read in a worker (`map.readGrids`), as particles carried by it (`addFlow`), their trails
 * colored by its speed. A clock sets the time: between two of the model's hours, the field goes from one to the
 * other. The model covers a box around France; out of it (the bitmap's missing points), no particle is born.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { windFields } from 'isard';
import { defineIsardMap } from 'isard/element';
import { clock } from '../../shared/clock.ts';
import { element, mapElement } from '../../shared/page.ts';

// `?still`: the particles moved a while then stopped, on no basemap (the visual tests: nothing to record but the file)
const still = new URLSearchParams(location.search).has('still');
const view = mapElement();

view.options = {
  basemap: still ? 'none' : 'osm-dark',
};
defineIsardMap();

const map = await view.ready;
/** The model's run: 24 October 2026 at 15:00 UTC */
const DAY = Date.UTC(2026, 9, 24);
const HOUR = 3_600_000;
// Its 10 m wind's east and north components at 15:00, 18:00 and 21:00, paired by time
const fields = windFields(await map.readGrids('../../wind-france/arome-wind-10m.grib2'));
const start = 18;
const wind = map.addFlow({
  fields,
  time: DAY + start * HOUR,
  playing: !still,
  // A finer model, a denser and slower field on screen than the world's
  density: 80,
  speed: 45,
});

if (still) {
  for (let i = 0; i < 90; i++) wind.step(1 / 60);
}

clock(element('clock'), {
  hour: start,
  label: '24 October (UTC)',
  onChange: (hour) => wind.setTime(DAY + hour * HOUR),
});

const button = element('play', HTMLButtonElement);
const show = () => {
  button.textContent = wind.playing ? '❚❚ Pause the wind' : '▶ Play the wind';
};

button.onclick = () => {
  if (wind.playing) wind.pause();
  else wind.play();
  show();
};
show();
