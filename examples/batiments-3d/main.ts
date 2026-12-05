/**
 * Bâtiments 3D: the IGN's buildings of France in 3D (3D Tiles 1.1: their roofs from the BD TOPO and the LiDAR HD, a
 * beta) over OpenFreeMap's Liberty style, its ground as images draped over the IGN relief (`raster`: the light way),
 * in place of its raised buildings where they have some (`vectors({ layers: its buildings, buildings3d })`: the
 * style's kept elsewhere); its trees, street lamps, furniture and labels, hidden behind the buildings. The buildings'
 * heights are altitudes, hence the relief. The streets stay geometry, to glow at night. A building clicked gives its
 * BD TOPO attributes (`pickFeature`). The camera tilts up to the
 * horizon (`maxPitch: 85`).
 */
import { batiments3d, GeoMap, isStreet, OPENFREEMAP_STYLES, Popup } from 'isard';
import { buildingTable, publicLabels } from '../shared/batiments-3d.ts';
import { element } from '../shared/page.ts';

/** A summer noon at the Opéra (a blue sky, a white light), and the night */
const DAY = new Date('2026-06-21T10:30:00Z');
const NIGHT = new Date('2026-06-21T21:30:00Z');

const map = await GeoMap.create(element('map'), {
  center: [2.3322, 48.8705],
  zoom: 16.8,
  pitch: 62,
  // Tilted up to the horizon, the sky over the city
  maxPitch: 85,
  bearing: -20,
  basemap: 'none',
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
  // Less drawn on a device that cannot keep up: fewer pixels, then no shadows, coarser buildings far away
  quality: 'auto',
  sun: { date: DAY },
});
const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

// The ground, the streets, the water as images draped over the relief: the light way under 3D buildings (as geometry
// on the relief, they cost some three times as much a frame)
tiles.raster({ layers: (l) => l.type !== 'fill-extrusion' });

// The streets as geometry (they glow at night), the buildings of Bâtiments 3D where it has some, a neutral grey,
// the style's raised elsewhere
const city = tiles.vectors({
  layers: (l) => l.type === 'fill-extrusion' || isStreet(l),
  buildings3d: batiments3d({ color: '#d0d0d0' }),
});

tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
tiles.lamps();
tiles.furniture();
// The streets, places and stations named, not the shops
tiles.labels({ layers: publicLabels });

const popup = new Popup({ maxWidth: '300px' });

map.on('click', async ({ point, lonLat }) => {
  const buildings = city.getBuildings3d();
  const properties = buildings && (await map.pickFeature(point, { layers: [buildings] }))?.feature?.properties;

  if (!properties || !lonLat) {
    popup.remove();

    return;
  }
  popup.setLonLat(lonLat).setDOMContent(buildingTable(properties)).addTo(map);
});

const night = element('night', HTMLButtonElement);

night.addEventListener('click', () => {
  const dark = night.textContent === 'Night';

  map.setSun({ date: dark ? NIGHT : DAY });
  night.textContent = dark ? 'Day' : 'Night';
});
