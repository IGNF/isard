/**
 * Paris by night in React: the 3D vector map of OpenFreeMap's Liberty style (`<VectorGeometry>`, the trees and the
 * labels in a small component) once the sun has set (`sun` with a date of the night): lit windows, glowing streets.
 */
import { OPENFREEMAP_STYLES } from 'isard';
import { IsardMap, useMap, VectorGeometry } from 'isard/react';
import { useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

/** The 21st of June, 23:30 in Paris */
const SUN = { date: new Date('2026-06-21T21:30:00Z') };

/** The trees of the style's parks and woods, and its labels, once the map is there; freed when unmounted */
const TreesAndLabels = () => {
  const map = useMap();

  useEffect(() => {
    if (!map) return;

    const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

    tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
    tiles.labels();

    return () => {
      tiles.destroy();
    };
  }, [map]);

  return null;
};

const App = () => (
  <>
    <IsardMap id="map" center={[2.3322, 48.8705]} zoom={16.4} pitch={70} bearing={-20} basemap="none" sun={SUN}>
      <VectorGeometry style={OPENFREEMAP_STYLES.liberty} />
      <TreesAndLabels />
    </IsardMap>
    <div className="panel">
      <h1>Paris by night</h1>
      <p>
        The 3D vector map once the sun has set: the windows of the buildings lit floor by floor, the streets glowing,
        the labels over them. Turn and tilt the map.
      </p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
