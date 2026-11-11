/**
 * A GeoPackage (#267): Briançon carried in one SQLite file read in place, its tile table reprojected from its
 * Lambert-93 grid (`map.addGeoPackage`), its forts read as GeoJSON (`openGeoPackage(url).features`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its options as attributes, the map awaited from it
 * (`ready`).
 */
import { openGeoPackage } from 'isard';
import { defineIsardMap } from 'isard/element';
import { DISC, FILL, FORTS, GPKG, IGN, LABEL, OUTLINE } from '../../shared/geopackage.ts';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

await map.addGeoPackage({ url: GPKG, attribution: IGN });

const forts = await openGeoPackage(GPKG).features(FORTS);
const polygons = forts.features.filter((f) => f.geometry?.type === 'Polygon');
const points = forts.features.filter((f) => f.geometry?.type === 'Point');

map.addFills({ data: polygons, ...FILL });
map.addLines({ data: polygons, ...OUTLINE });
map.addCircles({ data: points, ...DISC });
map.addSymbols({ data: forts, text: (p) => String(p.name ?? ''), ...LABEL });
