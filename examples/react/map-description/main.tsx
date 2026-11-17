/**
 * A map in JSON in React: the description (shared/map-description.json) given to `<IsardMap>` as its props; a button
 * brings it to another description (`map.setSpec`: only what changed applied), the description shown as the map gives
 * it back (`map.toSpec`).
 */
import type { GeoMap } from 'isard';
import { IsardMap } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { DESCRIPTION, toggled } from '../../shared/map-description.ts';
import { element } from '../../shared/page.ts';

const App = () => {
  const [map, setMap] = useState<GeoMap>();
  const [shown, setShown] = useState('');
  const show = (loaded: GeoMap) => setShown(JSON.stringify(loaded.toSpec(), null, 2));

  return (
    <>
      <IsardMap
        id="map"
        {...DESCRIPTION}
        onLoad={(loaded) => {
          setMap(loaded);
          show(loaded);
        }}
        onMoveEnd={() => map && show(map)}
      />
      <div className="panel">
        <h1>A map in JSON</h1>
        <p>
          The whole map in one JSON file: its scene, its layers (the communes read from the Géoplateforme by URL,
          colored by an expression of their population), its controls.
        </p>
        <p>
          <button
            type="button"
            onClick={async () => {
              if (!map) return;
              await map.setSpec(toggled(map.toSpec()));
              show(map);
            }}
          >
            Other basemap
          </button>{' '}
          brings it to another description: only what changed is applied.
        </p>
        <pre style={{ maxHeight: '30vh', overflow: 'auto', fontSize: 11 }}>{shown}</pre>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
