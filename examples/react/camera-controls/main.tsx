/**
 * Camera controls in React: each gesture turned on or off and their speeds, kept in a state and given to the map
 * (`map.setGestures`, from the handle `onLoad` gives); at street level (`setFirstPerson`), a free flight on the
 * keyboard: W, A, S, D (Z, Q, S, D on AZERTY), E and Q up and down, Shift faster.
 */
import type { GeoMap, Gestures } from 'isard';
import { IsardMap } from 'isard/react';
import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, STREET, SWITCHES } from '../../shared/camera-controls.ts';
import { element } from '../../shared/page.ts';

const App = () => {
  const [map, setMap] = useState<GeoMap>();
  const [gestures, setGestures] = useState<Gestures>({});
  const [street, setStreet] = useState(false);

  // The gestures as the state says
  useEffect(() => map?.setGestures(gestures), [map, gestures]);
  useEffect(() => {
    map?.setFirstPerson(street ? STREET : undefined);
    map?.getCanvas().focus();
  }, [map, street]);

  return (
    <>
      <IsardMap id="map" {...CAMERA} projection="mercator" basemap="osm-liberty" onLoad={setMap} />
      <div className="panel">
        <h1>Camera controls</h1>
        <p>
          Each gesture on or off, its speed. At street level, fly with W, A, S, D (Z, Q, S, D on AZERTY), E and Q up and
          down, Shift faster.
        </p>
        <p>
          {SWITCHES.map(([gesture, label]) => (
            <label key={gesture} style={{ display: 'block' }}>
              <input
                type="checkbox"
                checked={gestures[gesture] ?? true}
                onChange={(event) => setGestures({ ...gestures, [gesture]: event.target.checked })}
              />{' '}
              {label}
            </label>
          ))}
        </p>
        <p>
          <label>
            Zoom speed{' '}
            <input
              type="range"
              min={0.25}
              max={3}
              step={0.25}
              value={gestures.zoomSpeed ?? 1}
              onChange={(event) => setGestures({ ...gestures, zoomSpeed: Number(event.target.value) })}
            />
          </label>
        </p>
        <p>
          <button type="button" onClick={() => setStreet(!street)}>
            {street ? 'Back up' : 'Street level'}
          </button>
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
