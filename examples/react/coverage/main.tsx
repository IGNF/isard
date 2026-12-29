/**
 * A radar's coverage in React: from the Croix de Chamrousse (2253 m), where an aircraft flying at an altitude over the
 * valley of Grenoble is seen (green) and where the relief hides it (red), within 40 km (a `<Viewshed>` with
 * `altitude`), on the IGN relief; the altitude a state, chosen in the panel, an aircraft flying up the valley and
 * back at it (a models `<Layer>` on a path, played from `onLoad`). Or the volume the radar covers in space
 * (`volume`), the camera eased farther out.
 */
import type { GeoMap } from 'isard';
import { IsardMap, Layer, Viewshed } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import {
  AIRCRAFT,
  CAMERA,
  COVERAGES,
  type Coverage,
  cameraOf,
  coverageName,
  flight,
  flightAltitude,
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

/** The IGN's relief, made once: the map takes its options again when their object changes */
const TERRAIN = { model: 'ign' } as const;

const App = () => {
  const [coverage, setCoverage] = useState<Coverage>(2500);
  const map = useRef<GeoMap>(undefined);
  /** Another coverage: the camera farther out for the volume, back for an altitude */
  const choose = (next: Coverage) => {
    if ((next === 'volume') !== (coverage === 'volume')) map.current?.easeTo(cameraOf(next), 1500);
    setCoverage(next);
  };

  return (
    <>
      <IsardMap
        id="map"
        {...CAMERA}
        basemap="ign-ortho"
        terrain={TERRAIN}
        projection="mercator"
        time={0}
        onLoad={(loaded) => {
          map.current = loaded;
          loaded.play(PLAY);
        }}
      >
        <Viewshed {...radar(coverage)} />
        {/* The radar, marked and named on its summit */}
        <Layer type="circles" data={SITE} {...MARK} />
        <Layer type="symbols" data={SITE} text={name} {...LABEL} />
        {/* The aircraft flying up the valley and back at the altitude shown, above the sea */}
        <Layer
          type="models"
          url={AIRCRAFT}
          instances={flight(flightAltitude(coverage))}
          altitudeReference="sea"
          animation={PROPELLER}
        />
      </IsardMap>
      <div className="panel">
        <h1>A radar's coverage</h1>
        <p>
          From the radar on the Croix de Chamrousse (its white mark): an aircraft at this altitude is seen in green,
          hidden by the relief in red; or the space it covers, its volume.
        </p>
        <p className="buttons">
          {COVERAGES.map((c) => (
            <button key={c} type="button" className={c === coverage ? 'on' : undefined} onClick={() => choose(c)}>
              {coverageName(c)}
            </button>
          ))}
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
