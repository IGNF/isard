/**
 * Viewshed over a textured mesh: the photomesh of the Eurométropole de Strasbourg (2022, open data) in 3D Tiles, on
 * the IGN relief (RGE ALTI), around the cathedral. The mesh's surfaces are drawn into each observer's depth cube as the
 * relief is: its walls and roofs hide what lies behind them, and are tinted seen or hidden. Only the tiles the map
 * loaded for its view hide anything, at the detail chosen for the camera. A click on the map adds an observer where
 * the click meets the mesh, on a roof as on the ground; a click on its pin opens its settings (one popup open at a
 * time), and the pin drags over the mesh.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { observers } from '../../shared/observers.ts';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

map.addTiles3d({
  url: 'https://s3.eu-west-2.wasabisys.com/ems-sgct-photomaillage/ODACIT/EMS_PM2022/tileset.json',
  // Coarser than the Lille example's: a heavy mesh, drawn six times more from each observer
  maxScreenSpaceError: 16,
});

// On the cathedral's square, looking along its front
observers(map, { surfaces: true, defaults: { range: 400, direction: 60, fov: 90 } })([7.7499, 48.5816]);
