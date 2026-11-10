/**
 * A shader layer: the page's geometry drawn with its own WGSL among the layers (`map.addShaderLayer`), through the
 * engine's pipelines, so on WebGPU and on the WebGL2 fallback alike. One hexagonal prism instanced at 576 columns over
 * the centre of Paris (its corners a vertex, the columns' centres and heights an instance), lit and colored in the
 * shader; solid, so it casts its shadows in the sun and hides what stands behind it; picked as its column, which the
 * pointer lights.
 */
import { GeoMap } from 'isard';
import { element } from '../shared/page.ts';
import { CAMERA, SUN, shaderLayer } from '../shared/shader-layer.ts';

const map = await GeoMap.create(element('map'), {
  ...CAMERA,
  projection: 'mercator',
  basemap: 'ign-plan',
  sun: SUN,
});

const columns = map.addShaderLayer(shaderLayer());

// The column under the pointer, lit: its instance, the feature the shader gives the picking
map.on('hoverfeature', ({ hit }) => {
  columns.setUniform('hovered', hit?.layer === columns ? hit.index : -1);
});
