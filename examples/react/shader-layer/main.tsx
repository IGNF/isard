/**
 * A shader layer in React: the page's geometry drawn with its own WGSL among the layers (`<Layer type="shader">`),
 * through the engine's pipelines, so on WebGPU and on the WebGL2 fallback alike. One hexagonal prism instanced at 576
 * columns over the centre of Paris, lit and colored in the shader, casting its shadows in the sun; the column under
 * the pointer picked and lit.
 */
import type { ShaderLayer } from 'isard';
import { IsardMap, Layer, useMapEvent } from 'isard/react';
import { useRef } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { CAMERA, SUN, shaderLayer } from '../../shared/shader-layer.ts';

const COLUMNS = shaderLayer();

/** The columns, the one under the pointer lit: its uniform set on the handle, not through a state */
const Columns = () => {
  const columns = useRef<ShaderLayer>(undefined);

  useMapEvent('hoverfeature', ({ hit }) => {
    const layer = columns.current;

    layer?.setUniform('hovered', hit?.layer === layer ? hit.index : -1);
  });

  return <Layer ref={columns} type="shader" {...COLUMNS} />;
};

const App = () => (
  <>
    <IsardMap id="map" {...CAMERA} projection="mercator" basemap="ign-plan" sun={SUN}>
      <Columns />
    </IsardMap>
    <div className="panel">
      <h1>A shader layer</h1>
      <p>
        576 columns over the centre of Paris drawn by the page's own WGSL: one prism instanced at each, lit and colored
        by its height in the shader, casting its shadow in the sun, the column under the pointer picked.
      </p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
