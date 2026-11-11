/**
 * Elevations from DTED in React (#267): the relief of the Mont Blanc read from a DTED level 1 cell, composed over the
 * worldwide Terrain Tiles (`terrain={{ sources }}`): within the cell's degree its heights, beyond it the tiles'.
 */
import { IsardMap, Layer } from 'isard/react';
import { createRoot } from 'react-dom/client';
import { CAMERA, LABEL, SUMMIT, TERRAIN } from '../../shared/dted.ts';
import { element } from '../../shared/page.ts';

const name = (p: { name: string }) => p.name;

const App = () => (
  <>
    <IsardMap id="map" {...CAMERA} basemap="ign-ortho" terrain={TERRAIN} projection="mercator">
      <Layer type="symbols" data={SUMMIT} text={name} {...LABEL} />
    </IsardMap>
    <div className="panel">
      <h1>Elevations from DTED</h1>
      <p>
        The Mont Blanc's relief read from a DTED level 1 cell (3″ posts over its degree, made from the Copernicus DEM),
        over the worldwide Terrain Tiles beyond it.
      </p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
