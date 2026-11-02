/**
 * Wind: the wind 10 m above the ground over the whole world through a day, from the model's own file (NOAA's GFS, its
 * run of 22 October 2026 at 00:00 UTC, every 6 hours to the next midnight, every degree, in GRIB2) read in a worker
 * (`map.readGrids`), its components paired by time (`windFields`), as particles carried by it (`addFlow` with its
 * `fields`), their trails colored by its speed, on the globe. A clock sets the time (`setTime`): between two of the
 * model's hours, the field goes from one to the other. The particles are born in the view and move at the same speed
 * on screen at any zoom.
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
/** The model's run: 22 October 2026 at 00:00 UTC */
const RUN = Date.UTC(2026, 9, 22);
const HOUR = 3_600_000;
// Its 10 m wind's east and north components at 0, 6, 12, 18 and 24 hours, paired by time
const fields = windFields(await map.readGrids('../../wind/gfs-wind-10m.grib2'));
const start = 6;
const wind = map.addFlow({ fields, time: RUN + start * HOUR, playing: !still });

if (still) {
  for (let i = 0; i < 90; i++) wind.step(1 / 60);
}

clock(element('clock'), {
  hour: start,
  label: '22 October (UTC)',
  onChange: (hour) => wind.setTime(RUN + hour * HOUR),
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
