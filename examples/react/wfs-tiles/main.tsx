/**
 * A WFS followed as the camera moves, in React: the BD TOPO's buildings of Paris (Géoplateforme WFS) asked for tile by
 * tile around the view, as iTowns' `WFSSource` does, raised to their height. Moving the map asks for the tiles it comes
 * to and cancels those it leaves; never the whole city at once.
 */
import type { ExtrusionLayer } from 'isard';
import { IsardMap, useMap, useMapEvent } from 'isard/react';
import { useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

type Building = { hauteur: number | null };

/** The buildings followed while mounted; their count once the view settles */
const Buildings = ({ onCount }: { onCount: (count: number) => void }) => {
  const map = useMap();
  const buildings = useRef<ExtrusionLayer<Building>>(undefined);

  useEffect(() => {
    if (!map) return undefined;

    const layer = map.addExtrusions<Building>({ data: [], height: (p) => p.hauteur ?? 6, color: '#d9d6cc' });

    buildings.current = layer;
    map.followWfs(layer, { typeName: 'BDTOPO_V3:batiment', zoom: 16 });

    // Removed with the layer, its following stopped
    return () => layer.remove();
  }, [map]);
  useMapEvent('idle', () => {
    if (buildings.current) onCount(buildings.current.properties().length);
  });

  return null;
};

const App = () => {
  const [count, setCount] = useState<number>();

  return (
    <>
      <IsardMap
        id="map"
        center={[2.3376, 48.8606]}
        zoom={15.6}
        pitch={55}
        bearing={-20}
        basemap="ign-plan-grey-vector"
        projection="mercator"
      >
        <Buildings onCount={setCount} />
      </IsardMap>
      <div className="panel">
        <h1>A WFS followed</h1>
        <p>The BD TOPO's buildings asked for tile by tile around the view as it moves, never the whole city at once.</p>
        <p>{count === undefined ? ' ' : `${count.toLocaleString('en')} buildings around the view`}</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
