/**
 * A 3D vector map: Paris drawn from OpenFreeMap's Liberty style entirely as geometry, as Mapbox GL's Standard style
 * shows a city: its fills and lines sharp at any zoom and pitch, its buildings raised from the style's fill-extrusion
 * layer (`vectors()`), the trees of its parks and woods (`trees()`), their shadows (`setSun`) through a summer day
 * the slider sets, the night falling with lit windows and streets, its labels over them (`labels()`). A click picks a
 * building, a road or a park and names its style layer.
 */
import { GeoMap, OPENFREEMAP_STYLES, Popup } from 'isard';
import { element } from '../shared/page.ts';

/** A feature's name, else its height (a building's) */
const describe = ({ name, render_height: height }: Record<string, unknown>): string => {
  if (typeof name === 'string') return name;

  return typeof height === 'number' ? `${height} m high` : '';
};

const map = await GeoMap.create(element('map'), {
  center: [2.3376, 48.8606],
  zoom: 16.2,
  pitch: 65,
  bearing: 30,
  basemap: 'none',
});

/** The 21st of June in Paris (UTC + 2) at `hour`: the sun where it stands then, its shadows, the night after it sets */
const setHour = (hour: number) => {
  map.setSun({ date: new Date(Date.UTC(2026, 5, 21, 0, Math.round((hour - 2) * 60))) });
  element('time').textContent =
    `${String(Math.floor(hour)).padStart(2, '0')}:${String(Math.round((hour % 1) * 60)).padStart(2, '0')}`;
};
const hour = element('hour', HTMLInputElement);

hour.oninput = () => setHour(Number(hour.value));
// A summer evening by default: the sun low in the west, the shadows long toward the east
setHour(Number(hour.value));

const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });
const city = tiles.vectors();

tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
tiles.labels();

// What is under a click: the feature's style layer and its name or height
const popup = new Popup();

map.on('click', ({ point, lonLat }) => {
  const feature = map.pickFeature(point, { layers: [city] })?.feature;

  if (!lonLat || !feature || !('layer' in feature)) {
    popup.remove();

    return;
  }

  const what = describe(feature.properties ?? {});

  popup
    .setLonLat(lonLat)
    .setText(`${feature.layer}${what ? `: ${what}` : ''}`)
    .addTo(map);
});
