/**
 * Inside a shopping mall: Westfield Les 4 Temps at La Défense, its five floors stacked as they stand, as OpenStreetMap
 * maps them indoors (`indoor=*`, a `level` each): the shops colored by what they sell, their walls, the corridors,
 * the escalators and stairs climbing from floor to floor, the lifts, the toilets, the information desks and the
 * entrances, raised as geometry (`addExtrusions`) over the city's vector map, named at their floor (`addSymbols` with
 * a `height`). A floor, the walls or the names hidden to look inside; a click tells what is there. The features' style
 * is in `indoor.ts`, shared with the React version.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { type FeatureCollection, OPENFREEMAP_STYLES } from 'isard';
import { defineIsardMap } from 'isard/element';
import { Popup } from 'isard/ui';
import {
  CAMERA,
  CATEGORIES,
  describe,
  FLOORS,
  type Indoor,
  indoorBase,
  indoorColor,
  indoorFilter,
  indoorHeight,
  isNamed,
  nameFilter,
  nameHeight,
  nameText,
  WAYS,
} from '../../mall/indoor.ts';
import { element, mapElement } from '../../shared/page.ts';

const view = mapElement();

view.options = {
  ...CAMERA,
};
defineIsardMap();

const map = await view.ready;
const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.positron });

// The city flat around it (its buildings would hide the mall), its streets and places named but not its points of
// interest (the shops are the mall's)
tiles.vectors({ layers: (l) => l.type !== 'fill-extrusion' });
tiles.labels({ layers: (l) => !l.id.startsWith('poi') });

const data = (await (await fetch('../../mall/les-4-temps.geojson')).json()) as FeatureCollection<Indoor>;
/** What shows: every floor, the walls and the names at first */
const shown = { hidden: new Set<number>(), walls: true, names: true };
const indoor = map.addExtrusions<Indoor>({
  data,
  base: indoorBase,
  height: indoorHeight,
  color: indoorColor,
  filter: indoorFilter(shown),
});
const names = map.addSymbols<Indoor>({
  data: { type: 'FeatureCollection', features: data.features.filter((f) => isNamed(f.properties)) },
  text: nameText,
  height: nameHeight,
  size: (p) => (p.kind === 'room' ? 11 : 10),
  color: (p) => (p.kind === 'room' ? '#2b2f38' : indoorColor(p)),
  haloColor: '#ffffff',
  haloWidth: 1.5,
  maxWidth: 7,
  filter: nameFilter(shown),
});

/** A button that shows or hides something, the layers filtered again */
const toggle = (label: string, on: () => boolean, flip: () => void) => {
  const button = document.createElement('button');

  button.type = 'button';
  button.textContent = label;
  button.classList.toggle('on', on());
  button.onclick = () => {
    flip();
    button.classList.toggle('on', on());
    indoor.setFilter(indoorFilter(shown));
    names.setFilter(nameFilter(shown));
  };

  return button;
};

element('floors').append(
  ...FLOORS.map((floor) =>
    toggle(
      `Level ${floor}`,
      () => !shown.hidden.has(floor),
      () => {
        if (!shown.hidden.delete(floor)) shown.hidden.add(floor);
      },
    ),
  ),
  toggle(
    'Walls',
    () => shown.walls,
    () => {
      shown.walls = !shown.walls;
    },
  ),
  toggle(
    'Names',
    () => shown.names,
    () => {
      shown.names = !shown.names;
    },
  ),
);
element('legend').append(
  ...[...Object.values(CATEGORIES).slice(0, 5), ...Object.values(WAYS)].map(([label, color]) => {
    const item = document.createElement('span');
    const swatch = document.createElement('i');

    swatch.style.background = color;
    item.append(swatch, label);

    return item;
  }),
);

// What a click hits: a shop, a way between floors, a facility
const popup = new Popup();

map.on('click', async ({ point, lonLat }) => {
  const hit = await map.pickFeature(point, { layers: [indoor] });
  const p = hit && indoor.featureAt(hit.index)?.properties;
  const text = p && describe(p);

  if (!lonLat || !text) {
    popup.remove();

    return;
  }
  popup.setLonLat(lonLat).setText(text).addTo(map);
});
