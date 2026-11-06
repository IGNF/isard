/**
 * A radar's coverage in React: from the Croix de Chamrousse (2253 m), where an aircraft flying at an altitude over the
 * valley of Grenoble is seen (green) and where the relief hides it (red), within 40 km (a `<Viewshed>` with
 * `altitude`), on the IGN relief; the altitude a state, chosen in the panel.
 */
import { IsardMap, Viewshed } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { ALTITUDES, CAMERA, radar } from '../../shared/coverage.ts';
import { element } from '../../shared/page.ts';

const App = () => {
  const [altitude, setAltitude] = useState(ALTITUDES[1] ?? 2500);

  return (
    <>
      <IsardMap id="map" {...CAMERA} basemap="ign-ortho" terrain={{ model: 'ign' }} projection="mercator">
        <Viewshed {...radar(altitude)} />
      </IsardMap>
      <div className="panel">
        <h1>A radar's coverage</h1>
        <p>From the Croix de Chamrousse: an aircraft at this altitude is seen in green, hidden by the relief in red.</p>
        <p className="buttons">
          {ALTITUDES.map((a) => (
            <button key={a} type="button" className={a === altitude ? 'on' : undefined} onClick={() => setAltitude(a)}>
              {a} m
            </button>
          ))}
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
