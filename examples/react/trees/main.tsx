/**
 * Trees in React: the woods of the forest of Fontainebleau as 3D trees over the relief (`vectorTiles().trees()`, a
 * small component: the trees of vector tiles have no `<Layer>`), dense around the view's center.
 */
import { IsardMap, useMap } from 'isard/react';
import { useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

/** The trees of the basemap's data, once the map is there; their tiles freed when unmounted */
const Trees = () => {
  const map = useMap();

  useEffect(() => {
    if (!map) return;

    const tiles = map.vectorTiles();

    tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });

    return () => {
      tiles.destroy();
    };
  }, [map]);

  return null;
};

const App = () => (
  <>
    <IsardMap id="map" center={[2.6615, 48.4045]} zoom={16.3} pitch={72} bearing={20} basemap="osm-liberty" terrain>
      <Trees />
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
