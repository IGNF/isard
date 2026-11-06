/**
 * A photo thrown onto the scene: Robot8A's photo of the Hôtel de Ville of Paris (Panoramax, 2024, CC BY-SA 4.0) thrown
 * onto the BD TOPO's buildings from where it was taken (`addProjectedImage` and its camera), on the front it shows and
 * hidden where the camera does not see.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */
import { type BdTopoBuilding, bdtopoRoofs, geoplateformeWfs } from 'isard';
import { defineIsardMap } from 'isard/element';
import { mapElement } from '../../shared/page.ts';
import { AROUND, CAMERA, PHOTO } from '../../shared/projected-image.ts';

defineIsardMap();

const map = await mapElement().ready;
const buildings = await geoplateformeWfs<BdTopoBuilding>('BDTOPO_V3:batiment', AROUND);

map.addExtrusions({ data: buildings, ...bdtopoRoofs(), color: '#e8e2d4' });
await map.addProjectedImage({ image: PHOTO, camera: CAMERA });
