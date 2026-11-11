/**
 * Lines of sight in React: from the Aiguille du Midi (3842 m), whether the valley of Chamonix, the summits round it
 * and Courmayeur past the massif are seen (`addLineOfSight` once the map is there: the scene's depth drawn from the
 * terrace looking at each point), each line green up to the first surface in the way and red past it, on the IGN
 * relief over the worldwide Terrain Tiles and its orthophotos over Sentinel-2, each point named (`<Layer type="symbols">`); what each measured listed (`measure`), and the relief under the
 * line picked (the result's `profile`).
 */
import { type GeoMap, geoplateformeWmts, type LineOfSightResult } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, describe, FROM, NAMES, profileOf, SENTINEL, TARGETS, TERRAIN } from '../../shared/line-of-sight.ts';

/** The IGN's orthophotos, over Sentinel-2 */
const ORTHO = geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg' });

import { element } from '../../shared/page.ts';

/** The relief under a line, the line green up to the obstacle, red past it */
const Profile = ({ result }: { result: LineOfSightResult }) => {
  const { width, height, area, ground, seen, hidden, obstacle } = profileOf(result);

  return (
    <svg viewBox={`0 0 ${width} ${height}`} width="100%" role="img" aria-label="The relief under the line">
      <path d={area} fill="#d9d4c7" />
      <path d={ground} fill="none" stroke="#7a705c" strokeWidth={1.5} />
      <path d={seen} stroke="#2f9e44" strokeWidth={2.5} />
      <path d={hidden} stroke="#e03131" strokeWidth={2.5} />
      {obstacle && <circle cx={obstacle[0]} cy={obstacle[1]} r={4} fill="#e03131" />}
    </svg>
  );
};

const App = () => {
  const [lines, setLines] = useState<[name: string, result: LineOfSightResult][]>([]);
  const [picked, setPicked] = useState<string>(TARGETS[0]?.[0] ?? '');

  // The lines drawn once the map is there, each listed once measured
  const look = (map: GeoMap) => {
    TARGETS.forEach(([name, to]) => {
      void map
        .addLineOfSight({ from: FROM, to })
        .measure()
        .then((result) => setLines((listed) => [...listed, [name, result]]));
    });
  };
  const shown = lines.find(([name]) => name === picked);

  return (
    <>
      <IsardMap id="map" {...CAMERA} basemap="none" terrain={TERRAIN} projection="mercator" onLoad={look}>
        <Layer type="raster" {...SENTINEL} />
        <Layer type="raster" {...ORTHO} />
        <Layer type="symbols" {...NAMES} />
      </IsardMap>
      <div className="panel">
        <h1>Lines of sight</h1>
        <p>
          From the Aiguille du Midi: green up to what stands in the way, red past it. Pick a line for the relief under
          it.
        </p>
        <ul>
          {lines.map(([name, result]) => (
            <li
              key={name}
              onClick={() => setPicked(name)}
              onKeyDown={() => setPicked(name)}
              style={{ cursor: 'pointer' }}
            >
              {describe(name, result)}
            </li>
          ))}
        </ul>
        {shown && (
          <>
            <p>Under the line to {shown[0]}:</p>
            <Profile result={shown[1]} />
          </>
        )}
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
