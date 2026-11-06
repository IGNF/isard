/**
 * A video in the scene: MDN's sample video (CC0) thrown onto the Hôtel de Ville of Paris from the middle of its square,
 * as a projector would at a show (`addVideo` and its camera): on the building's front and the square the projector
 * sees, the BD TOPO's buildings raised so that they catch it and hide what lies behind them; and on a screen standing
 * in the square (`addVideo` and its corners), hidden behind what stands before it.
 */
import { type BdTopoBuilding, bdtopoRoofs, GeoMap, geoplateformeWfs } from 'isard';
import { element } from '../shared/page.ts';
import { AROUND, CAMERA, PROJECTOR, SCREEN, VIDEO } from '../shared/video.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, basemap: 'ign-ortho', projection: 'mercator' });
const buildings = await geoplateformeWfs<BdTopoBuilding>('BDTOPO_V3:batiment', AROUND);

map.addExtrusions({ data: buildings, ...bdtopoRoofs(), color: '#e8e2d4' });
map.addVideo({ video: VIDEO, camera: PROJECTOR });
map.addVideo({ video: VIDEO, corners: SCREEN });
