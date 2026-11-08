/**
 * An EPT point cloud in React: the USGS's LiDAR of Los Angeles (2016, 75 billion points, 3DEP, public domain), an
 * Entwine Point Tile read by its `ept.json`, its nodes' LAZ files decoded in the workers. Downtown, colored by class.
 */
import { IsardMap, Layer } from 'isard/react';
import { createRoot } from 'react-dom/client';
import { EPT_CAMERA, EPT_URL } from '../../shared/ept.ts';
import { element } from '../../shared/page.ts';

const App = () => (
  <>
    <IsardMap id="map" {...EPT_CAMERA} projection="mercator">
      <Layer type="pointcloud" url={EPT_URL} colorBy="classification" edl pointBudget={2_000_000} />
    </IsardMap>
    <div className="panel">
      <h1>An EPT point cloud</h1>
      <p>
        The USGS's LiDAR of Los Angeles, an Entwine Point Tile of 75 billion points, read by its ept.json as the camera
        moves.
      </p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
