/**
 * Airspace volumes over Grenoble (#265): areas between a floor and a ceiling (`map.addVolumes`), each above the relief
 * or the sea, translucent, hidden by the mountains before them. A radar's range rings; a flight in space tested
 * against the volumes (`along`); the volume under the pointer picked. The areas are made up, not the published
 * airspace.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes (the relief set once
 * it is there), the map awaited from it (`ready`).
 */
import { rangeRings } from 'isard';
import { defineIsardMap } from 'isard/element';
import {
  AIRSPACE,
  type Airspace,
  describe,
  FLIGHT,
  FLIGHT_LINE,
  LABEL,
  RADAR,
  RADII,
  VOLUME_STYLE,
} from '../../shared/airspace.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

map.setTerrain({ model: 'ign' });

const volumes = map.addVolumes<Airspace>({ data: AIRSPACE, ...VOLUME_STYLE });
const { rings, labels } = rangeRings(RADAR, RADII);

map.addSymbols<Airspace>({ data: AIRSPACE, text: (p) => p.name, ...LABEL });
map.addLines({ data: rings, color: '#fff', width: 1.5, dash: [3, 2] });
map.addSymbols({ data: labels, text: (p) => p.label, ...LABEL, size: 11 });
map.addLines({ data: FLIGHT_LINE, color: '#fff', width: 3, altitudeReference: 'sea' });

const hovered = element('hovered');

map.on('hoverfeature', ({ hit }) => {
  const feature = hit?.layer === volumes ? volumes.featureAt(hit.index) : undefined;

  hovered.textContent = feature ? describe(feature.properties) : 'Point at a volume';
});
await map.whenIdle();
element('crossings').replaceChildren(
  ...volumes.along(FLIGHT).map(({ feature, from, to }) => {
    const item = document.createElement('li');

    item.textContent = `${volumes.featureAt(feature)?.properties.name}: points ${from + 1} to ${to + 1}`;

    return item;
  }),
);
