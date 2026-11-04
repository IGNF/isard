/**
 * A square of Paris in Gaussian splats in React: a `<Layer type="tiles3d">` of the capture cut into 3D Tiles with levels
 * of detail (`bun run splats:tiles`), the detail the view needs drawn only. No basemap: the scene is not georeferenced.
 */
import { IsardMap, Layer } from 'isard/react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { CAMERA, TILESET } from '../../shared/splats-paris.ts';

const App = () => (
  <>
    <IsardMap id="map" {...CAMERA} basemap="none" projection="mercator">
      <Layer type="tiles3d" url={TILESET} />
    </IsardMap>
    <div className="panel">
      <h1>A square of Paris in splats</h1>
      <p>
        A square captured as 10 million Gaussian splats, cut into 3D Tiles with levels of detail: only the detail the
        view needs is drawn, smoothly.
      </p>
      <p className="credit">Splats: © their authors, CC BY 4.0.</p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
