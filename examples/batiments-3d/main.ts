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

// `#small`, for the visual tests: one tile of Bâtiments 3D at Clamart served next to the page (tests/visual/data, made
// by `python3 scripts/test/visual-tiles3d-data.py`), alone: no basemap, no relief
const small = location.hash === '#small';

const map = await GeoMap.create(element('map'), {
  ...(small ? { center: [2.2556, 48.7997], zoom: 15.6 } : { center: [2.3322, 48.8705], zoom: 16.8 }),
  pitch: small ? 55 : 62,
  // Tilted up to the horizon, the sky over the city
  maxPitch: 85,
  bearing: -20,
  basemap: 'none',
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  ...(small ? {} : { terrain: { model: 'ign' } }),
  // Less drawn on a device that cannot keep up: fewer pixels, then no shadows, coarser buildings far away
  quality: 'auto',
  sun: { date: DAY },
});

/** The ground, the streets, the water and the buildings of OpenFreeMap's Liberty style, Bâtiments 3D's where it has
 * some: what the buildings picked are looked for in */
const basemap = () => {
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

  return city;
};
const city = small ? undefined : basemap();
const alone = small
  ? map.addTiles3d(batiments3d({ url: '/data/batiments-3d-small/tileset.json', color: '#d0d0d0' }))
  : undefined;

const popup = new Popup({ maxWidth: '300px' });

map.on('click', async ({ point, lonLat }) => {
  const buildings = city ? city.getBuildings3d() : alone;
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
