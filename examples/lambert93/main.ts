/**
 * Data in Lambert-93 on a Web Mercator map: the Géoplateforme's PLAN IGN as served in its Lambert-93 tile matrix set
 * (2154_10cm_6_20), reprojected by the engine, over OpenFreeMap's basemap (or the same map in its Web Mercator
 * grid, to compare); the arrondissements of Paris from its WFS in EPSG:2154 (the collection names its CRS, the layers
 * reproject it); a GPX file: a boat trip down the Seine and its bridges. Lambert-93's kilometric grid over it, the
 * pointer's coordinates in Lambert-93, the compass facing its grid north. Web Mercator's grid beside it and
 * Lambert-93's rectangle, shaded: the two grids part away from Paris, the rectangle bends, as each view draws them. The map itself drawn flat in Lambert-93 (as
 * iTowns' `PlanarView`), its kilometric grid then square, in Web Mercator, or on the globe.
 */
import { GeoMap, type RasterLayer } from 'isard';
import { geoplateformeWfs, geoplateformeWmts, IGN_ATTRIBUTION } from 'isard/geoplateforme';
import { CoordinatesControl, NavigationControl } from 'isard/ui';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  center: [2.317, 48.8595],
  zoom: 13.2,
  projection: 'mercator',
  attributionControl: { customAttribution: IGN_ATTRIBUTION },
});

/** PLAN IGN in each grid of the Géoplateforme: its layer, matrix set and format */
const GRIDS = {
  '2154_10cm_6_20': ['GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93', 'image/jpeg'],
  PM: ['GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2', 'image/png'],
} as const;
const isGrid = (key: string): key is keyof typeof GRIDS => key in GRIDS;

/** PLAN IGN in a grid: Lambert-93 (reprojected) or Web Mercator (as the engine draws it) */
const plan = (matrixSet: keyof typeof GRIDS) => {
  const [layer, format] = GRIDS[matrixSet];

  return map.addRaster(geoplateformeWmts(layer, { matrixSet, format, opacity: 0.6 }));
};
let raster: RasterLayer = plan('2154_10cm_6_20');

// Working in Lambert-93: its kilometric grid kept to its area of use, the rectangle of that area shaded under it (its
// edges straight in Lambert-93, bent as the view draws them), the pointer's coordinates in it (a click copies them),
// the compass facing its north; Web Mercator's grid to compare, its lines the meridians and parallels
const mercatorGrid = map.addCrsGrid({ crs: 'EPSG:3857', color: '#c2410c', opacity: 0.8, labels: false });
map.addCrsGrid({ crs: 'EPSG:2154', footprint: { color: '#2563eb' } });
map.addControl(new NavigationControl({ north: 'EPSG:2154' }), 'top-right');
map.addControl(new CoordinatesControl({ crs: 'EPSG:2154' }), 'bottom-left');

// The arrondissements in Lambert-93: their `crs` member is enough
const arrondissements = await geoplateformeWfs(
  'ADMINEXPRESS-COG.LATEST:arrondissement_municipal',
  [2.25, 48.83, 2.4, 48.89],
  {
    srsName: 'EPSG:2154',
  },
);
const boundaries = map.addLines({ data: arrondissements, color: '#7a2e8e', width: 2.5, dash: [2, 1.5] });

// A GPX file: the track as a line, the waypoints as discs and labels
const trip = { url: 'seine.gpx', format: 'gpx' } as const;
map.addLines({ data: trip, color: '#fff', width: 7, opacity: 0.9 });

map.addLines({ data: trip, color: '#1764c4', width: 3.5 });
const bridges = map.addCircles({ data: trip, color: '#fff', radius: 5, strokeColor: '#1764c4', strokeWidth: 2.5 });
// The labels take the waypoints, once the discs' layer has read the file
await bridges.whenLoaded();
map.addSymbols({
  data: bridges.features(),
  text: (p) => String(p.name ?? ''),
  filter: (p) => p.time !== undefined,
  size: 12,
  color: '#0f3d7a',
  haloColor: '#fff',
  haloWidth: 1.5,
  // Above and below the river in turn, over the basemap's labels of the river
  anchor: (_, i) => (i % 2 ? 'top' : 'bottom'),
  offset: (_, i) => [0, i % 2 ? 0.7 : -0.7],
  overlap: true,
});

const opacity = element('opacity', HTMLInputElement);
Object.keys(GRIDS)
  .filter(isGrid)
  .forEach((id) => {
    element(id).onclick = () => {
      raster.remove();
      raster = plan(id);
      raster.setStyle({ opacity: Number(opacity.value) });
      raster.moveBefore(boundaries);
      Object.keys(GRIDS).forEach((other) => {
        element(other).classList.toggle('on', other === id);
      });
    };
  });
opacity.oninput = () => raster.setStyle({ opacity: Number(opacity.value) });

const showGrids = element('grids', HTMLInputElement);
showGrids.onchange = () => {
  mercatorGrid.lines.setStyle({ visible: showGrids.checked });
};

// The map's own projection: Web Mercator, a flat view in Lambert-93, or the globe
const VIEWS = { 'view-mercator': 'mercator', 'view-2154': 'EPSG:2154', 'view-globe': 'globe' } as const;

Object.entries(VIEWS).forEach(([id, projection]) => {
  element(id).onclick = () => {
    map.setProjection(projection);
    Object.keys(VIEWS).forEach((other) => {
      element(other).classList.toggle('on', other === id);
    });
  };
});
