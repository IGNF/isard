/**
 * Trees in React: the woods of the forest of Fontainebleau as 3D trees over the relief (`<Trees>` in a
 * `<VectorTiles>` of the basemap's data), dense around the view's center.
 */
import { IsardMap, Trees, VectorTiles } from 'isard/react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const App = () => (
  <>
    <IsardMap id="map" center={[2.6615, 48.4045]} zoom={16.3} pitch={72} bearing={20} basemap="osm-liberty" terrain>
      <VectorTiles>
        <Trees colors={{ crown: [0.2, 0.42, 0.12, 1] }} />
      </VectorTiles>
    </IsardMap>
    <div className="panel">
      <h1>Trees</h1>
      <p>
        The woods of the forest of Fontainebleau as 3D trees over the relief, scattered by the workers over the vector
        tiles. Turn and tilt the map, zoom in to walk among them.
      </p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
