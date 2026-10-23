/**
 * Wind: the wind 10 m above the ground over the whole world (NOAA's GFS model, 22 October 2026 at 00:00 UTC, every
 * half degree), as particles carried by it (`addFlow`), their trails colored by its speed, on the globe. The field is
 * an image (`flowFieldFromImage`: the east component in red, the north one in green); the particles are born in the
 * view and move at the same speed on screen at any zoom: zoom in on a storm, turn the globe.
 */
import { flowFieldFromImage, GeoMap } from 'isard';
import { element } from '../shared/page.ts';

// `?still`: the particles moved a while then stopped, on no basemap (the visual tests: nothing to record but the field)
const still = new URLSearchParams(location.search).has('still');
const map = await GeoMap.create(element('map'), {
  center: [-30, 45],
  zoom: 2.4,
  basemap: still ? 'none' : 'osm-dark',
});
// Every half degree from 0° to 359.5° east and from 90° north to 90° south; the ranges the image's bytes span (m/s)
const field = await flowFieldFromImage('gfs-wind.png', { bounds: [0, -90, 359.5, 90], u: [-41, 36], v: [-47, 41] });
const wind = map.addFlow({ field, playing: !still });

if (still) {
  for (let i = 0; i < 90; i++) wind.step(1 / 60);
}

const button = element('play', HTMLButtonElement);
const show = () => {
  button.textContent = wind.playing ? '❚❚ Pause' : '▶ Play';
};

button.onclick = () => {
  if (wind.playing) wind.pause();
  else wind.play();
  show();
};
show();
