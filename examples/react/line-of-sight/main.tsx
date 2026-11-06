/**
 * Lines of sight in React: from the Aiguille du Midi (3842 m), whether the valley of Chamonix, the summits round it
 * and Courmayeur past the massif are seen (`addLineOfSight` once the map is there: the scene's depth drawn from the
 * terrace looking at each point), each line green up to the first surface in the way and red past it, on the IGN
 * relief; what each measured listed (`measure`).
 */
import type { GeoMap } from 'isard';
import { IsardMap } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, describe, FROM, TARGETS } from '../../shared/line-of-sight.ts';
import { element } from '../../shared/page.ts';

const App = () => {
  const [lines, setLines] = useState<string[]>([]);

  // The lines drawn once the map is there, each listed once measured
  const look = (map: GeoMap) => {
    TARGETS.forEach(([name, to]) => {
      void map
        .addLineOfSight({ from: FROM, to })
        .measure()
        .then((result) => setLines((listed) => [...listed, describe(name, result)]));
    });
  };

  return (
    <>
      <IsardMap
        id="map"
        {...CAMERA}
        basemap="ign-ortho"
        terrain={{ model: 'ign' }}
        projection="mercator"
        onLoad={look}
      />
      <div className="panel">
        <h1>Lines of sight</h1>
        <p>From the Aiguille du Midi: green up to what stands in the way, red past it.</p>
        <ul>
          {lines.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
