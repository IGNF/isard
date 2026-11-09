/**
 * A Shapefile: the communes around Lyon from the IGN's ADMIN EXPRESS, a zipped Shapefile in Lambert-93
 * (`loadShapefile`: its `.shp`, `.dbf`, `.prj` and `.cpg` read in the page, reprojected from the `.prj`), as fills
 * colored by their population through a ramp, their outlines and their names. A Shapefile dropped on the map, or
 * opened, is added the same way, the view fitted to it: its zip, or its `.shp` with the parts beside it.
 */
import { GeoMap, IGN_ATTRIBUTION, loadShapefile } from 'isard';
import { element } from '../shared/page.ts';
import { boundsOf, CAMERA, type Commune, RAMP, shapefilesOf } from '../shared/shapefile.ts';

const map = await GeoMap.create(element('map'), {
  ...CAMERA,
  projection: 'mercator',
  // The communes are the IGN's data
  attributionControl: { customAttribution: IGN_ATTRIBUTION },
});

const communes = await loadShapefile<Commune>('communes-lyon.zip');
const fills = map.addFills({ data: communes, color: '#999', opacity: 0.6, ramp: RAMP });

// One value per feature, colored by the ramp: one texture upload
fills.setValues(Float32Array.from(communes.features, (f) => f.properties.population));
map.addLines({
  data: communes,
  color: '#fff',
  width: [
    [9, 0.5],
    [14, 2],
  ],
});
map.addSymbols({
  data: communes,
  text: (p) => p.nom_offici,
  size: [
    [10, 10],
    [14, 14],
  ],
  color: '#1d2433',
  haloColor: '#fff',
  haloWidth: 1.5,
  minZoom: 10.5,
});

// A Shapefile of the user's: its fills and outlines, the view fitted to it
const status = element('status');
const add = (files: Iterable<File>) => {
  shapefilesOf(files).forEach(async (read) => {
    try {
      const data = await read;
      const bounds = boundsOf(data);

      map.addFills({ data, color: '#2f7fc4', opacity: 0.35 });
      map.addLines({ data, color: '#174f80', width: 1.5 });
      if (bounds) map.fitBounds(bounds, { padding: 40 });
      status.textContent = `${data.features.length} features added`;
    } catch (error) {
      status.textContent = error instanceof Error ? error.message : String(error);
    }
  });
};

window.addEventListener('dragover', (event) => event.preventDefault());
window.addEventListener('drop', (event) => {
  event.preventDefault();
  add(event.dataTransfer?.files ?? []);
});
const open = element('open', HTMLInputElement);

open.addEventListener('change', () => add(open.files ?? []));
