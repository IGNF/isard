/**
 * Airspace volumes over Grenoble (#265): areas between a floor and a ceiling (`map.addVolumes`), each above the relief
 * or the sea, translucent, hidden by the mountains before them: a control zone from the ground, a terminal area over
 * it up to FL 115, a restricted area round a summit (a point and its `radius`), a low-flying corridor up the
 * Grésivaudan 150 to 600 m above the ground (a line and its `width`). A radar's range rings (`rangeRings`); a flight
 * in space (`addLines` with `altitudeReference: 'sea'`) tested against the volumes (`along`): the stretches it spends in
 * each, listed in the panel; the volume under the pointer picked and described. The areas are made up, not the
 * published airspace.
 */
import { GeoMap, rangeRings } from 'isard';
import {
  AIRSPACE,
  type Airspace,
  CAMERA,
  describe,
  FLIGHT,
  FLIGHT_LINE,
  LABEL,
  RADAR,
  RADII,
  VOLUME_STYLE,
} from '../shared/airspace.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  ...CAMERA,
  basemap: 'ign-ortho',
  terrain: { model: 'ign' },
  projection: 'mercator',
});
const volumes = map.addVolumes<Airspace>({ data: AIRSPACE, ...VOLUME_STYLE });

// The volumes named on the ground under them
map.addSymbols<Airspace>({ data: AIRSPACE, text: (p) => p.name, ...LABEL });
// The radar's range rings, labelled at their north
const { rings, labels } = rangeRings(RADAR, RADII);

map.addLines({ data: rings, color: '#fff', width: 1.5, dash: [3, 2] });
map.addSymbols({ data: labels, text: (p) => p.label, ...LABEL, size: 11 });
// The flight in space, above the sea
map.addLines({ data: FLIGHT_LINE, color: '#fff', width: 3, altitudeReference: 'sea' });

// The stretches of the flight in each volume, once the relief is there (heights above the ground stand on it)
const crossings = element('crossings');

await map.whenIdle();
crossings.replaceChildren(
  ...volumes.along(FLIGHT).map(({ feature, from, to }) => {
    const item = document.createElement('li');

    item.textContent = `${volumes.featureAt(feature)?.properties.name}: points ${from + 1} to ${to + 1}`;

    return item;
  }),
);

// The volume under the pointer
const hovered = element('hovered');

map.on('hoverfeature', ({ hit }) => {
  const feature = hit?.layer === volumes ? volumes.featureAt(hit.index) : undefined;

  hovered.textContent = feature ? describe(feature.properties) : 'Point at a volume';
});
