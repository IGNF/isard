/**
 * A radar's coverage in React: from the Croix de Chamrousse (2253 m), where an aircraft flying at an altitude over the
 * valley of Grenoble is seen (green) and where the relief hides it (red), within 40 km (a `<Viewshed>` with
 * `altitude`), on the IGN relief; the altitude a state, chosen in the panel, an aircraft flying up the valley and
 * back at it (a models `<Layer>` on a path, played from `onLoad`).
 */
import { IsardMap, Layer, Viewshed } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import {
  AIRCRAFT,
  ALTITUDES,
  CAMERA,
  flight,
  LABEL,
  MARK,
  PLAY,
  PROPELLER,
  radar,
  SITE,
} from '../../shared/coverage.ts';
import { element } from '../../shared/page.ts';

/** The radar's label: its name */
const name = (p: { name: string }) => p.name;

const App = () => {
  const [altitude, setAltitude] = useState(ALTITUDES[1] ?? 2500);

  return (
    <>
      <IsardMap
        id="map"
        {...CAMERA}
        basemap="ign-ortho"
        terrain={{ model: 'ign' }}
        projection="mercator"
        time={0}
        onLoad={(map) => map.play(PLAY)}
      >
        <Viewshed {...radar(altitude)} />
        {/* The radar, marked and named on its summit */}
        <Layer type="circles" data={SITE} {...MARK} />
        <Layer type="symbols" data={SITE} text={name} {...LABEL} />
        {/* The aircraft flying up the valley and back at the altitude shown, above the sea */}
        <Layer
          type="models"
          url={AIRCRAFT}
          instances={flight(altitude)}
          altitudeReference="sea"
          animation={PROPELLER}
        />
      </IsardMap>
      <div className="panel">
        <h1>A radar's coverage</h1>
        <p>
          From the radar on the Croix de Chamrousse (its white mark): an aircraft at this altitude is seen in green,
          hidden by the relief in red.
        </p>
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
