/**
 * A GeoPackage (#267, the DGIWG profile's files): Briançon carried in one SQLite file, read in place by range requests.
 * Its tile table (PLAN IGN in the Géoplateforme's Lambert-93 tile matrix set) drawn as a raster layer, reprojected from
 * its grid as a WMTS's (`map.addGeoPackage`); its feature table (the forts, in Lambert-93) read as GeoJSON in
 * longitudes and latitudes (`openGeoPackage(url).features`) and drawn with the feature layers. Over OpenStreetMap's
 * basemap beyond the file's area.
 */
import { GeoMap, openGeoPackage } from 'isard';
import { CAMERA, DISC, FILL, FORTS, GPKG, IGN, LABEL, OUTLINE } from '../shared/geopackage.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, projection: 'mercator' });

await map.addGeoPackage({ url: GPKG, attribution: IGN });

const forts = await openGeoPackage(GPKG).features(FORTS);
const polygons = forts.features.filter((f) => f.geometry?.type === 'Polygon');
const points = forts.features.filter((f) => f.geometry?.type === 'Point');

map.addFills({ data: polygons, ...FILL });
map.addLines({ data: polygons, ...OUTLINE });
map.addCircles({ data: points, ...DISC });
map.addSymbols({ data: forts, text: (p) => String(p.name ?? ''), ...LABEL });
