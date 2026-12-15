/**
 * Wind in the streets: the wind through the streets of Paris around the Louvre, as particles at street level between
 * the buildings of OpenFreeMap's Liberty style (`addStreetWind`): the air goes round the blocks and faster
 * through the narrow streets (a potential flow round the buildings' footprints, computed in a worker). The wind far
 * away is NOAA's GFS model's at the map's center (`windAt` over its GRIB2 file, read by `map.readGrids`), at the hour a
 * clock sets: as it turns, the streets' flow turns with it at once (`setWind`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { OPENFREEMAP_STYLES } from 'isard';
import { defineIsardMap } from 'isard/element';
import { clock } from '../../shared/clock.ts';
import { element, mapElement } from '../../shared/page.ts';

// `?still`: the particles moved a while then stopped (the visual tests)
const still = new URLSearchParams(location.search).has('still');
defineIsardMap();

const map = await mapElement().ready;
const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

tiles.vectors();
tiles.labels();

/** The model's run: 22 October 2026 at 00:00 UTC, its 10 m wind every 6 hours */
const RUN = Date.UTC(2026, 9, 22);
const HOUR = 3_600_000;
const fields = map.windFields(await map.readGrids('../../wind/gfs-wind-10m.grib2'));
const streets = map.addStreetWind({
  styleUrl: OPENFREEMAP_STYLES.liberty,
  colors: [
    [0, '#1d4e89'],
    [2, '#2a9d8f'],
    [4, '#e9c46a'],
    [7, '#e76f51'],
    [10, '#9b2226'],
  ],
  width: 2.5,
  density: 90,
  speed: 120,
  playing: !still,
});

/** The model's wind at the map's center at `hour` (UTC) for the streets, and in words */
const setHour = (hour: number) => {
  const wind = map.windAt(fields, RUN + hour * HOUR, map.getCamera().center) ?? [0, 0];
  const [u, v] = wind;
  const from = ((Math.atan2(-u, -v) * 180) / Math.PI + 360) % 360;
  const points = ['north', 'north-east', 'east', 'south-east', 'south', 'south-west', 'west', 'north-west'];

  streets.setWind(wind);
  element('wind').textContent = `${Math.hypot(u, v).toFixed(1)} m/s from the ${points[Math.round(from / 45) % 8]}`;
};
const start = 12;

setHour(start);
clock(element('clock'), { hour: start, label: '22 October (UTC)', onChange: setHour });
if (still) {
  await streets.ready;
  for (let i = 0; i < 120; i++) streets.step(1 / 60);
}
