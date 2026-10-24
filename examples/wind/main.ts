/**
 * Wind: the wind 10 m above the ground over the whole world through a day (NOAA's GFS model, its run of 22 October
 * 2026 at 00:00 UTC, every 3 hours to the next midnight, every degree), as particles carried by it (`addFlow` with
 * its `fields` at their times), their trails colored by its speed, on the globe. A clock sets the time
 * (`setTime`): between two of the model's hours, the field goes from one to the other. The fields are one image
 * (`flowFieldsFromImage`: one under the other, the east component in red, the north one in green); the particles are
 * born in the view and move at the same speed on screen at any zoom.
 */
import { flowFieldsFromImage, GeoMap } from 'isard';
import { clock } from '../shared/clock.ts';
import { element } from '../shared/page.ts';

// `?still`: the particles moved a while then stopped, on no basemap (the visual tests: nothing to record but the field)
const still = new URLSearchParams(location.search).has('still');
const map = await GeoMap.create(element('map'), {
  center: [-30, 45],
  zoom: 2.4,
  basemap: still ? 'none' : 'osm-dark',
});
/** The model's run: 22 October 2026 at 00:00 UTC, its hours from there */
const RUN = Date.UTC(2026, 9, 22);
const HOUR = 3_600_000;
// Every degree from 0° to 359° east and from 90° north to 90° south, 9 hours; the ranges the image's bytes span (m/s)
const fields = await flowFieldsFromImage('gfs-wind-24h.png', {
  bounds: [0, -90, 359, 90],
  u: [-43, 35],
  v: [-37, 51],
  count: 9,
});
const start = 6;
const wind = map.addFlow({
  fields: fields.map((field, k) => ({ time: RUN + k * 3 * HOUR, field })),
  time: RUN + start * HOUR,
  playing: !still,
});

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
