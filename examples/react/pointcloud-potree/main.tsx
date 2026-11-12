/**
 * A Potree point cloud in React: iTowns' sample lion (Potree 2.0, Brotli), read by ranges and decoded in the workers,
 * stood in the Tuileries by a Transverse Mercator of its own (`crs`).
 */
import { transverseMercator } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { LION_FRAME, LION_OFFSET, POTREE_CAMERA, POTREE_URL } from '../../shared/potree.ts';

const LION = transverseMercator(LION_FRAME);

const App = () => (
  <>
    <IsardMap id="map" {...POTREE_CAMERA} projection="mercator">
      <Layer type="pointcloud" url={POTREE_URL} crs={LION} geoid={false} verticalOffset={LION_OFFSET} colorBy="rgb" />
    </IsardMap>
    <div className="panel">
      <h1>A Potree point cloud</h1>
      <p>iTowns' sample lion, a Potree 2.0 octree compressed by Brotli, read by ranges and stood in the Tuileries.</p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
