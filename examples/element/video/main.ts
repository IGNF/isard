/**
 * A video in the scene: MDN's sample video (CC0) thrown onto the Hôtel de Ville of Paris from the middle of its square,
 * as a projector would at a show (`addVideo` and its camera): on the building's front and the square the projector
 * sees, the BD TOPO's buildings raised so that they catch it and hide what lies behind them; and on a screen standing
 * in the square (`addVideo` and its corners), hidden behind what stands before it.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */
import { type BdTopoBuilding, bdtopoRoofs, geoplateformeWfs } from 'isard';
import { defineIsardMap } from 'isard/element';
import { mapElement } from '../../shared/page.ts';
import { AROUND, PROJECTOR, SCREEN, VIDEO } from '../../shared/video.ts';

defineIsardMap();

const map = await mapElement().ready;
const buildings = await geoplateformeWfs<BdTopoBuilding>('BDTOPO_V3:batiment', AROUND);

map.addExtrusions({ data: buildings, ...bdtopoRoofs(), color: '#e8e2d4' });
map.addVideo({ video: VIDEO, camera: PROJECTOR });
map.addVideo({ video: VIDEO, corners: SCREEN });
