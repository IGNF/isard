/**
 * Find a building: the tallest buildings around the Opéra found by their attributes in the BD TOPO (its WFS: their
 * footprint, their ground's altitude, their height), listed in a table. A double click on one frames it from its ground
 * to its roof (`fitBounds` with a box in space), loads the tiles of Bâtiments 3D over it to their finest level, whether
 * in view yet or not (`refine`), finds it there by its BD TOPO id (`find`) and colors it (`featureColor`).
 */
import { batiments3d, GeoMap } from 'isard';
import { type Building, tallest } from '../shared/find-building.ts';
import { element } from '../shared/page.ts';
import { HIGHLIGHT } from '../shared/tallest.ts';

const map = await GeoMap.create(element('map'), {
  center: [2.3317, 48.8708],
  zoom: 15.6,
  pitch: 50,
  bearing: -20,
  basemap: 'ign-plan',
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
});
const buildings = map.addTiles3d(batiments3d({ color: '#d0d0d0' }));
const status = element('status');

/** Frames a building, loads its tiles to their finest level, then finds and colors it */
const show = async ({ cleabs, box }: Building) => {
  const isIt = (properties: Record<string, unknown>) => properties.cleabs === cleabs;

  status.textContent = 'Loading its tiles…';
  map.fitBounds(box, { pitch: 55, padding: 80, fly: true });
  await buildings.refine(box);
  buildings.setStyle({ featureColor: (properties) => (isIt(properties) ? HIGHLIGHT : undefined) });
  status.textContent = buildings.find(isIt) ? 'Found in Bâtiments 3D.' : 'Not in Bâtiments 3D.';
};

const found = await tallest(12, (lonLat) => map.geoidHeight(lonLat));
const table = element('buildings', HTMLTableElement);

found.forEach((building) => {
  const row = table.insertRow();

  row.insertCell().textContent = building.use;
  row.insertCell().textContent = `${building.height.toFixed(0)} m`;
  row.title = building.cleabs;
  row.addEventListener('dblclick', () => {
    show(building).catch((error: unknown) => {
      status.textContent = String(error);
    });
  });
});
status.textContent = `${found.length} buildings: double click one.`;
