/**
 * A WFS followed as the camera moves: the BD TOPO's buildings of Paris (Géoplateforme WFS) asked for tile by tile around
 * the view, as iTowns' `WFSSource` does, raised to their height. Moving the map asks for the tiles it comes to and
 * cancels those it leaves; never the whole city at once.
 */
import { GeoMap } from 'isard';
import { element } from '../shared/page.ts';

type Building = { hauteur: number | null };

const map = await GeoMap.create(element('map'), {
  center: [2.3376, 48.8606],
  zoom: 15.6,
  pitch: 55,
  bearing: -20,
  basemap: 'ign-plan-grey-vector',
  projection: 'mercator',
});

const buildings = map.addExtrusions<Building>({
  data: [],
  height: (p) => p.hauteur ?? 6,
  color: '#d9d6cc',
});
const followed = map.followWfs(buildings, { typeName: 'BDTOPO_V3:batiment', zoom: 16 });

// What is loaded, once the view settles
map.on('idle', () => {
  element('info').textContent = `${followed.data.features.length.toLocaleString('en')} buildings around the view`;
});
