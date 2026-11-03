/**
 * Gaussian splats in React: a `<Layer type="tiles3d">` of a tileset of splats (glTF `KHR_gaussian_splatting`, SPZ),
 * read as other 3D Tiles: the tiles of the view's detail, each one's splats sorted back to front as the view turns.
 */
import { IsardMap, Layer } from 'isard/react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { CAMERA, TILESET } from '../../shared/splats.ts';

const App = () => (
  <>
    <IsardMap id="map" {...CAMERA} basemap="osm-positron" projection="mercator">
      <Layer type="tiles3d" url={TILESET} />
    </IsardMap>
    <div className="panel">
      <h1>Gaussian splats</h1>
      <p>
        A grain elevator captured as 2.8 million Gaussian splats, in 3D Tiles (glTF KHR_gaussian_splatting, SPZ): the
        tiles of the view's detail, each one's splats blended back to front.
      </p>
      <p className="credit">3D-Tiles-RendererJS-3DGS-Plugin (William Liu, Apache-2.0).</p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
