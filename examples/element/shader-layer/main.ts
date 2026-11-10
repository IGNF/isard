/**
 * A shader layer: the page's geometry drawn with its own WGSL among the layers (`map.addShaderLayer`), on WebGPU and
 * on the WebGL2 fallback alike. One hexagonal prism instanced at 576 columns over the centre of Paris, casting its
 * shadows in the sun, the column under the pointer picked and lit.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the sun its
 * `options`, the map awaited from it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { mapElement } from '../../shared/page.ts';
import { SUN, shaderLayer } from '../../shared/shader-layer.ts';

const view = mapElement();

view.options = { sun: SUN };
defineIsardMap();

const map = await view.ready;
const columns = map.addShaderLayer(shaderLayer());

map.on('hoverfeature', ({ hit }) => {
  columns.setUniform('hovered', hit?.layer === columns ? hit.index : -1);
});
