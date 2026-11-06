/**
 * A photo thrown onto the scene: Robot8A's photo of the Hôtel de Ville of Paris (Panoramax, 2024, CC BY-SA 4.0) thrown
 * onto the BD TOPO's buildings from where it was taken (`addProjectedImage` and its camera), on the front it shows and
 * hidden where the camera does not see.
 */
import { type BdTopoBuilding, bdtopoRoofs, GeoMap, geoplateformeWfs } from 'isard';
import { element } from '../shared/page.ts';
import { AROUND, CAMERA, PHOTO, VIEW } from '../shared/projected-image.ts';

const map = await GeoMap.create(element('map'), { ...VIEW, basemap: 'ign-ortho', projection: 'mercator' });
const buildings = await geoplateformeWfs<BdTopoBuilding>('BDTOPO_V3:batiment', AROUND);

map.addExtrusions({ data: buildings, ...bdtopoRoofs(), color: '#e8e2d4' });
await map.addProjectedImage({ image: PHOTO, camera: CAMERA });
