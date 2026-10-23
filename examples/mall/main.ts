/**
 * Inside a shopping mall: Westfield Les 4 Temps at La Défense, its shops, corridors, walls and pillars as
 * OpenStreetMap maps them indoors (`indoor=*`, a `level` each; each floor's plate drawn around them, each shop's walls
 * along its outline), raised as geometry (`addExtrusions`) over the city's vector map. One floor at a time, its shops
 * colored by what they sell and named (`addSymbols`), or all five floors stacked apart; a click on a shop tells what
 * it is. The style of the features is in `indoor.ts`, shared with the React version.
 */
import { type FeatureCollection, GeoMap, OPENFREEMAP_STYLES, Popup } from 'isard';
import { element } from '../shared/page.ts';
import {
  CAMERAS,
  CATEGORIES,
  describeShop,
  FLOORS,
  type Floor,
  type Indoor,
  indoorColor,
  indoorStyle,
} from './indoor.ts';

const map = await GeoMap.create(element('map'), { ...CAMERAS.floor, basemap: 'none' });
const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.positron });

// The city flat around it (its buildings would hide the mall), its streets and places named but not its points of
// interest (the shops are the mall's)
tiles.vectors({ layers: (l) => l.type !== 'fill-extrusion' });
tiles.labels({ layers: (l) => !l.id.startsWith('poi') });

const data = (await (await fetch('les-4-temps.geojson')).json()) as FeatureCollection<Indoor>;
const indoor = map.addExtrusions<Indoor>({ data, color: indoorColor, ...indoorStyle(2) });
const names = map.addSymbols<Indoor>({
  data: {
    type: 'FeatureCollection',
    features: data.features.filter((f) => f.properties.kind === 'room' && f.properties.name),
  },
  text: (p) => p.name ?? '',
  size: 11,
  color: '#2b2f38',
  haloColor: '#ffffff',
  haloWidth: 1.5,
  maxWidth: 7,
});
const shown = { floor: 2 as Floor };

/** Shows a floor alone, or all of them stacked apart (without the names: they lie on the ground) */
const show = (floor: Floor) => {
  if ((floor === 'all') !== (shown.floor === 'all')) map.easeTo(floor === 'all' ? CAMERAS.all : CAMERAS.floor);
  shown.floor = floor;

  const { base, height, filter } = indoorStyle(floor);

  indoor.setStyle({ base, height });
  indoor.setFilter(filter);
  names.setVisible(floor !== 'all');
  names.setFilter(filter);
  document.querySelectorAll<HTMLButtonElement>('#floors button').forEach((b) => {
    b.classList.toggle('on', b.value === String(floor));
  });
};

element('floors').append(
  ...[...FLOORS.map(String), 'all'].map((value) => {
    const button = document.createElement('button');

    button.type = 'button';
    button.value = value;
    button.textContent = value === 'all' ? 'All floors' : `Level ${value}`;
    button.onclick = () => show(value === 'all' ? 'all' : Number(value));

    return button;
  }),
);
element('legend').append(
  ...Object.values(CATEGORIES)
    .slice(0, 5)
    .map(([label, color]) => {
      const item = document.createElement('span');
      const swatch = document.createElement('i');

      swatch.style.background = color;
      item.append(swatch, label);

      return item;
    }),
);
show(2);

// What a click hits: a shop's name, what it sells, its floors
const popup = new Popup();

map.on('click', ({ point, lonLat }) => {
  const hit = map.pickFeature(point, { layers: [indoor] });
  const p = hit && indoor.featureAt(hit.index)?.properties;

  if (!lonLat || (p?.kind !== 'room' && p?.kind !== 'partition')) {
    popup.remove();

    return;
  }
  popup.setLonLat(lonLat).setText(describeShop(p)).addTo(map);
});
